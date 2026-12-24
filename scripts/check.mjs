// `npm run check`: todas las comprobaciones, una detrás de otra. Se para en la primera que falle.
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const rust = join(root, "src-tauri");
const steps = [
  ["Textos en los dos idiomas", "npm run texts", root],
  ["Estilo de la interfaz", "npm run lint", root],
  // Rust necesita la interfaz compilada: va dentro del programa.
  ["Tipos y compilación de la interfaz", "npm run build", root],
  ["Estilo de Rust", "cargo clippy --lib --tests -- -D warnings", rust],
  ["Pruebas de Rust", "cargo test --lib", rust],
];

for (const [name, command, cwd] of steps) {
  console.log(`\n── ${name}`);
  const { status } = spawnSync(command, { stdio: "inherit", cwd, shell: true });
  if (status !== 0) {
    console.error(`\nHa fallado: ${name}`);
    process.exit(status ?? 1);
  }
}
console.log("\nTodo bien.");
