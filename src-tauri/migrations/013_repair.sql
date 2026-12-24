-- Arreglos de datos que dejaron versiones anteriores. No cambia ninguna tabla.

-- Una unidad entera como carpeta de la biblioteca se guardaba sin la barra ("D:"), que para Windows es la carpeta
-- actual de esa unidad, no su raíz.
UPDATE OR IGNORE libraries SET path = path || '\' WHERE path GLOB '[A-Za-z]:';
UPDATE OR IGNORE files SET path = substr(path, 1, 2) || '\' || substr(path, 3) WHERE path GLOB '[A-Za-z]:[^\/]*';

-- Fotogramas que no se pudieron sacar: también se apuntaba así cuando solo era que el disco no estaba conectado.
UPDATE items SET frame = NULL WHERE frame = '';
