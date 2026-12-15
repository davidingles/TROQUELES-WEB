# Reglas del proyecto — Troqueles Vicente 2.0

## Flujo obligatorio al terminar cualquier cambio de código

Siempre que una petición del usuario implique **modificar código o recursos del proyecto** (no cuando sea solo una pregunta o consulta sin cambios), al finalizar la tarea debes ejecutar estos pasos en orden antes de dar la respuesta final:

1. **Verificar pruebas:** ejecutar `cargo test` y asegurarse de que todas pasan sin errores.
2. **Generar el ejecutable `.exe` en release:** ejecutar `cargo build --release` y copiar `target\release\troqueles-vicente-2.exe` a la raíz del proyecto como `troqueles-vicente-2.exe` (si el archivo no está bloqueado por una instancia abierta; si está abierto, avisar al usuario).
3. **Commit en Git:** ejecutar siempre `git add .` desde la raíz del proyecto antes de cada commit, revisar los cambios preparados y crear un `git commit` solo con los cambios relevantes del proyecto con un mensaje claro y descriptivo en español. Nunca incluir archivos ignorados ni binarios `.exe` en el commit.
4. **Push al repositorio remoto:** ejecutar `git push` a la rama actual (`main`) y confirmar en la respuesta final que el `.exe`, el commit y el push se han completado correctamente.
