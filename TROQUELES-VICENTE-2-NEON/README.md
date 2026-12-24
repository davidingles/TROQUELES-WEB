# Troqueles Vicente 2.0 · ASTRA

Editor CAD nativo para Windows x64, desarrollado en Rust con egui, wgpu y rstar. Permite dibujar en milímetros, clasificar cortes y hendidos, plegar cajas y comparar distribuciones de paletizado.

## Uso en Windows

Abre **troqueles-vicente-2.exe**. Necesitas un controlador gráfico compatible con wgpu. El catálogo de fábrica y las texturas de cartón están integrados en el ejecutable. Para conservar tus diseños al moverlo a otro equipo, copia también tus proyectos, las carpetas de datos personales que uses (`assets/user-models`, `estampas`, `modelos`) y los archivos de favoritos y recientes. Usa una carpeta con permiso de escritura.

| Acción | Teclas |
| --- | --- |
| Abrir AI, PDF, SVG, DXF, DWG, CIM o proyecto JSON | Ctrl+O |
| Guardar proyecto editable, con diálogo de destino | Ctrl+S |
| Seleccionar, mover, acotar | S, G, M |
| Línea, lápiz, texto | L, N, A |
| Centrar la vista en el puntero | P |
| Alternar entre añadir y quitar de la selección | Espacio |
| Desplazar la selección en milímetros | Enter, escribe X e Y separados por un espacio y pulsa Enter |
| Rectángulo, círculo, triángulo o estrella | C repetidamente |
| Recortar, intersección, extender | T, I, F |
| Espejo, matriz, encuadrar todo | O, R, Q |
| Deshacer y rehacer | Ctrl+Z, Ctrl+Y |

## CimPACK (.cim)

Pulsa **CIM** junto al icono de carpeta, usa **Ctrl+O** o arrastra el archivo desde el Explorador. El lector funciona en local y convierte las pulgadas internas a milímetros. **Ctrl+S** guarda una copia editable en `.tv2.json`. El CIM original se conserva.

- Los códigos 93 y 110 se interpretan como corte azul y el 120 como hendido rojo. Se conservan las capas de origen y se despliegan los bloques. Las curvas se pueden editar y los círculos se mantienen agrupados.
- Los recortes, la madera, los registros, los sellos, las notas y los códigos desconocidos se separan como referencias. Si hay cortes o hendidos, estas capas empiezan ocultas. En **Capas**, activa el ojo de **Aux ·** para verlas y pulsa **Q** para encuadrar. Si solo hay referencias, se muestran desde el inicio.
- SVG y DXF exportan los vectores visibles a escala 1:1. Las referencias visibles se agrupan en `TV2_REFERENCE`. Desactiva las capas auxiliares antes de preparar el corte. Mide una distancia conocida y revisa la leyenda y los rótulos, que pueden llevar códigos de cuchilla o de hendido en el original.

Se ha probado la lectura con CimPACK P11.0.3. Las líneas de construcción ocultas se omiten, los textos se leen en horizontal y los puentes de cuchilla no se reproducen. Si encuentra una entidad binaria incompatible o un bloque ausente, el lector avisa y conserva el dibujo abierto.

## PDF con capas

Abre el **.pdf** con **Ctrl+O** y elige la página si hay varias. Se usa el mismo lector local y las mismas reglas de corte, hendido y textura que para Illustrator. **Capas PDF** permite cambiar qué capas se imprimen y actualizar la gráfica desde el original. Guarda en **.tv2.json** para conservar el proyecto. El lector requiere Python 3 con PyMuPDF. Si el PDF está aplanado o escaneado, vuelve a exportarlo desde el diseño original conservando la capa vectorial del troquel separada de la gráfica.

## Adobe Illustrator

Abre el archivo **.ai** con **Ctrl+O**. La lectura directa usa la representación PDF con capas que guarda Illustrator. Necesita Python 3 con PyMuPDF en el equipo que importa. Se puede instalar con `python -m pip install pymupdf`. El lector está integrado en el ejecutable y trabaja en local.

- Coloca los trazos técnicos en una capa **TROQUEL**, **TQ** o **Dieline**. Si hay varias mesas o la capa es ambigua, elige la mesa y la capa al abrir. Los textos y las áreas sin trazo de esa capa no se convierten en cuchillas.
- El CAD convierte los puntos a milímetros y conserva los manejadores de las curvas. Si el diseño distingue tipos de trazo, interpreta los rojos, magentas o discontinuos como hendidos y el resto como cortes. Si no se distinguen, estima los hendidos por geometría. Revisa la clasificación antes de fabricar.
- Las otras capas visibles se componen en una textura exterior, limitada al entorno del troquel y a 6144 píxeles por lado o al límite de la GPU si es menor. El plano y la textura comparten posición y escala. Con caras cerradas se abre la vista dividida. Si hay bisagras, el visor muestra el plegado a 90°. Si hay varias piezas independientes, por ejemplo una tapa y su fondo, se pliegan por separado en la misma escena.
- **Capas AI** permite seleccionar las capas de gráfica y volver a leer la última versión guardada del AI sin sustituir el CAD. Si cambió el troquel de origen, vuelve a abrir el diseño. La sincronización es manual y de Illustrator hacia el CAD. El original permanece intacto.
- Guarda en **.tv2.json** para conservar la textura y los vectores aunque el AI deje de estar disponible. Para actualizar la gráfica tras reabrir el proyecto, selecciona el original cuando se solicite.
- Si la lectura directa falla, **Leer copia con Illustrator** usa Illustrator instalado en Windows para generar un PDF por capas desde una copia temporal. Comprueba los vínculos a imágenes y las fuentes. Los diseños ya aplanados pueden carecer de trazos o capas recuperables.

## Proyectos y exportaciones

Guarda en **.tv2.json** para seguir editando. Conserva los trazos, curvas, guías, cotas manuales, textos, rellenos, base y apoyo, cartón, pistas de animación, gráfica y fotografía. Las versiones anteriores pueden leer la geometría. Si vuelves a guardar desde una versión anterior puedes perder los datos nuevos. El historial de deshacer pertenece a la sesión.

El menú del disquete permite exportar SVG y DXF en milímetros, PDF 1:1 o ajustado a A4, OBJ estático, GLB animado con texturas y escenas de Blender. Para generar **.blend** hace falta Blender instalado. La publicación web requiere conexión y credenciales de GitHub.

El botón **Plotter** abre la exportación DXF a escala 1:1. Para enviar el trabajo a la máquina, abre ese archivo en el programa de tu plotter.

Para comprobar un plegado, abre un plano con cortes y hendidos, cambia a **2D + 3D** y pulsa **90°** bajo la vista 3D. La escala completa llega a 180°, por lo que 90° aparece al 50 %. Guarda con **Ctrl+S** si quieres conservar esa posición. Mover el control de previsualización por sí solo no activa el aviso de cambios pendientes.

La importación DXF respeta las unidades compatibles de `$INSUNITS` y asume milímetros cuando no se especifican. Las curvas se muestrean para operaciones con segmentos. Revisa cotas, escala y clasificación antes de fabricar, especialmente al recibir archivos de otro programa.

## Compilación y pruebas

La prueba de integración AI genera un diseño temporal y requiere Python 3 con PyMuPDF. Para compilar el ejecutable basta con la cadena de herramientas de Rust.

```powershell
cargo test --locked -- --include-ignored
cargo build --release --locked
cargo test --release --locked benchmark_sparse_dielines -- --ignored --nocapture
```

El binario se genera en `target/release/troqueles-vicente-2.exe`. El último comando mide la detección de caras y círculos en un dibujo de 12.000 segmentos.
