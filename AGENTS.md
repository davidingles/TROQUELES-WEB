# Flujo de trabajo del repositorio

Después de cada modificación del código, completa estos pasos antes de entregar el trabajo.

1. En el código Rust (`TROQUELES-VICENTE-2-NEON`), respeta estrictamente ownership, borrowing y `#![deny(unsafe_code)]`: no introduzcas `unsafe` ni punteros crudos para esquivar el borrow checker (rediseña el flujo o las estructuras de datos), y valida siempre con `cargo check --locked` y `cargo test --locked`.
2. Ejecuta las pruebas correspondientes y corrige los fallos. Para el CAD, ejecuta `cargo test --locked` desde `TROQUELES-VICENTE-2-NEON`.
2. Genera el ejecutable de Windows con `cargo build --release --locked` en esa carpeta. Copia `target/release/troqueles-vicente-2.exe` a `TROQUELES-VICENTE-2-NEON/troqueles-vicente-2.exe`. Si está en uso, conserva la compilación en `target/release` y avisa al usuario.
3. Revisa los cambios y crea un commit descriptivo en español solo con los archivos de la tarea. Incluye siempre los cambios de la base de datos compartida de la biblioteca (`TROQUELES-VICENTE-2-NEON/assets/user-models/*.json` y `TROQUELES-VICENTE-2-NEON/biblioteca_favoritos.json`). Excluye ejecutables, `recent_files.json`, archivos ignorados, credenciales/tokens, datos personales y cambios ajenos.
4. Ejecuta `git push` a la rama actual y verifica que el remoto contiene el commit.
5. Antes de dar por terminado el trabajo, vuelve a leer la petición del usuario y sus aclaraciones. Comprueba una por una que has atendido todas sus instrucciones y completa cualquier punto pendiente.
6. Informa del resultado de las pruebas, la ubicación del ejecutable, el commit y el push. Indica cualquier bloqueo pendiente.

Respeta también las instrucciones específicas de cada subcarpeta.
