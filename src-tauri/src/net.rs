//! Descargas grandes (la actualización de la app, las notas de IMDb). El cliente HTTP corta a los 30 segundos en
//! total, que en una conexión lenta no da para bajar un archivo de muchos MB: aquí lo que se limita es el tiempo sin
//! recibir nada.

use anyhow::{Result, bail};
use futures::StreamExt;
use std::time::Duration;

/// Tiempo sin recibir nada con el que se da la descarga por perdida.
const STALL: Duration = Duration::from_secs(30);
/// Tope por si el servidor va soltando datos sin acabar nunca.
const TOTAL: Duration = Duration::from_secs(3600);

/// Descarga entera a memoria. `progress` recibe los bytes que se llevan.
pub async fn download(request: reqwest::RequestBuilder, progress: impl FnMut(usize)) -> Result<Vec<u8>> {
    download_with(request, STALL, progress).await
}

async fn download_with(request: reqwest::RequestBuilder, stall: Duration, mut progress: impl FnMut(usize)) -> Result<Vec<u8>> {
    let response = tokio::time::timeout(stall, request.timeout(TOTAL).send()).await??.error_for_status()?;
    let expected = response.content_length();
    let mut stream = response.bytes_stream();
    let mut bytes = Vec::with_capacity(expected.unwrap_or(0).min(200_000_000) as usize);
    while let Some(chunk) = tokio::time::timeout(stall, stream.next()).await? {
        bytes.extend_from_slice(&chunk?);
        progress(bytes.len());
    }
    if expected.is_some_and(|n| n != bytes.len() as u64) {
        bail!("download_incomplete");
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Servidor de una sola respuesta: `parts` trozos de 10 bytes, uno cada `every`. Anuncia siempre 100 bytes.
    fn server(parts: usize, every: Duration) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let _ = s.read(&mut [0u8; 2048]);
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n");
            for _ in 0..parts {
                std::thread::sleep(every);
                if s.write_all(&[b'x'; 10]).is_err() {
                    return;
                }
            }
            // Sin cerrar todavía: si faltan trozos, es una conexión que se ha quedado colgada.
            std::thread::sleep(Duration::from_secs(2));
        });
        url
    }

    /// Un cliente con el límite total muy corto, como el de la app con una conexión lenta.
    fn client() -> reqwest::Client {
        reqwest::Client::builder().timeout(Duration::from_millis(300)).build().unwrap()
    }

    #[tokio::test]
    async fn slow_but_steady_download_finishes() {
        let url = server(10, Duration::from_millis(60));
        // Con el límite total del cliente no llega.
        assert!(client().get(server(10, Duration::from_millis(60))).send().await.unwrap().bytes().await.is_err());
        let mut seen = 0;
        let bytes = download_with(client().get(url), Duration::from_millis(500), |n| seen = n).await.unwrap();
        assert_eq!((bytes.len(), seen), (100, 100));
    }

    #[tokio::test]
    async fn stalled_download_gives_up() {
        let url = server(3, Duration::from_millis(10));
        assert!(download_with(client().get(url), Duration::from_millis(200), |_| {}).await.is_err());
    }
}
