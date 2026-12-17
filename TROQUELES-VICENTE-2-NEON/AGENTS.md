# Reglas del proyecto — Troqueles Vicente 2.0

## Flujo obligatorio al terminar cualquier cambio de código

Siempre que una petición del usuario implique **modificar código o recursos del proyecto** (no cuando sea solo una pregunta o consulta sin cambios), al finalizar la tarea debes ejecutar estos pasos en orden antes de dar la respuesta final:

1. **Verificar pruebas:** ejecutar `cargo test` y asegurarse de que todas pasan sin errores.
2. **Generar el ejecutable `.exe` en release:** ejecutar `cargo build --release` y copiar `target\release\troqueles-vicente-2.exe` a la raíz del proyecto como `troqueles-vicente-2.exe` (si el archivo no está bloqueado por una instancia abierta; si está abierto, avisar al usuario).
3. **Commit en Git:** revisa los cambios y crea un `git commit` con los archivos relevantes de la tarea e incluye siempre la base de datos compartida de la biblioteca (`assets/user-models/*.json` y `biblioteca_favoritos.json`) con un mensaje claro y descriptivo en español. Nunca incluir `recent_files.json`, tokens/credenciales, archivos ignorados ni binarios `.exe` en el commit.
4. **Push al repositorio remoto:** ejecutar `git push` a la rama actual (`main`) y confirmar en la respuesta final que el `.exe`, el commit y el push se han completado correctamente.
