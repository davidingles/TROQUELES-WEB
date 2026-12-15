# Troqueles Vicente · Revisión de ASTRA para Windows x64

14 de diciembre de 2026

## Resultado

**Troqueles-Vicente-ASTRA.exe** es una aplicación gráfica para Windows x64 de 20.102.144 bytes. La compilación optimizada, la copia probada en Windows y la copia de entrega tienen el mismo SHA-256. Se conservó intacto el ejecutable anterior `troqueles-vicente-2.exe`.

```text
6D6D75753A8BDCEC4CAAD734E57A1CE6BFC0B8D913352536A7F3D886A548BD84
```

| Comprobación | Resultado |
| --- | --- |
| Desarrollo | 91 aprobadas, 0 fallidas, 0 omitidas |
| Compilación optimizada | 91 aprobadas, 0 fallidas, 0 omitidas |
| Clippy, grupo de corrección | Sin errores. El compilador emitió 34 avisos en el ejecutable optimizado. |
| Prueba manual en Windows | Apertura SVG, vista dividida, plegado a 90°, Ctrl+S, reinicio del lienzo y reapertura del proyecto desde Recientes. Se recuperaron los 16 segmentos y el plegado a 90°. |

Puedes repetir el ejemplo con [el plano SVG](ejemplos/Bandeja-ASTRA.svg) y [el proyecto guardado](ejemplos/Bandeja-ASTRA.tv2.json). Abre cada archivo desde la aplicación y selecciona **2D + 3D**.

## Rendimiento medido

Mediana de cinco ejecuciones en este equipo con la compilación optimizada, 3.000 rectángulos independientes y 12.000 segmentos. En cada ejecución se verificaron las 3.000 caras y la ausencia de círculos. La segunda medición cuantifica el coste de descartar candidatos en un plano rectangular. Los tiempos dependen de la geometría y del equipo.

| Operación | Antes | Entrega | Aceleración |
| --- | ---: | ---: | ---: |
| Construcción de caras | 101,53 ms | 26,78 ms | 3,79× |
| Detección de círculos | 498,92 ms | 6,65 ms | 75,03× |

## Plan ejecutado

1. Compilar el proyecto local con las versiones de dependencias fijadas en Cargo.lock y ejecutar la batería original.
2. Construir casos que reproduzcan fallos de geometría, importación y persistencia. Medir los dos algoritmos más costosos sobre un dibujo de referencia.
3. Corregir el código, reducir cálculos repetidos e integrar el catálogo de fábrica en el ejecutable.
4. Probar en modo de desarrollo y optimizado, abrir el programa de Windows, comprobar un plegado conocido y verificar la copia de entrega.

## Qué cambió

| Área | Cambios y comprobaciones |
| --- | --- |
| Caras y bisagras | Búsqueda espacial de intersecciones con R-tree. Orden estable de aristas y tolerancia en milímetros para conservar bisagras próximas en segmentos largos. |
| Círculos y limpieza | Búsqueda de extremos por celdas. Se comprueba que las circunferencias estén completas y tengan un mismo tipo de trazo. Un corte interior conserva los dos extremos del hendido. |
| Rendimiento | Se reutilizan las detecciones de círculos, los colores y las longitudes mientras no cambia el documento. Se evitan copias de fotografías al deshacer. El paletizado usa un índice para comprobar colisiones. |
| SVG y DXF | Lectura de notación científica, arcos elípticos y números compactos en SVG. Factores de unidad y curvatura de polilíneas DXF, incluido el tramo de cierre. Validación de coordenadas. |
| Proyectos | Ctrl+S guarda geometría, base, cartón, plegado y gráfica. La escritura temporal protege el archivo anterior si el guardado falla. Se comprueban identificadores y dimensiones de las texturas antes de sustituir el proyecto abierto. |
| Vista dividida | Encuadre del plano al cambiar de vista. Corrección del plegado automático cuando las caras ya se habían calculado en 2D. Se respeta el reinicio manual de la animación. |
| Distribución | El ejecutable incorpora 2.148 modelos del catálogo y 56 bandejas automontables. Se probó la lectura de los datos integrados sin la carpeta externa. Los diseños personales se mantienen aparte. |

## Pruebas y alcance

Las 69 pruebas originales pasaron. Siete casos añadidos reprodujeron errores antes de corregirlos. Cubren círculos incompletos o de estilos mixtos, coordenadas inválidas, arcos SVG, unidades y curvatura DXF, bisagras cercanas e identificadores inestables. La batería ampliada comprueba también guardado interrumpido, deshacer y rehacer, apertura consecutiva de documentos, paletizado y exportación 3D.

El caso manual es una bandeja de base 200 × 100 mm y paredes de 50 mm. El desarrollo de 300 × 200 mm contiene 16 segmentos, 1.000 mm de corte, 600 mm de hendido, cinco caras y cuatro bisagras. La prueba automatizada comprueba la altura a 90° con tolerancia para el grosor del cartón.

El equipo de prueba usa Windows x64 y una NVIDIA GeForce GTX 1060 de 6 GB con Vulkan. La exportación a .blend requiere Blender, instalado en el equipo de prueba. El botón Plotter prepara un DXF 1:1 para el programa de la máquina. No se envió ningún trabajo a equipos físicos ni se publicó contenido en GitHub. Conviene verificar unidades y cotas de los archivos de terceros antes de fabricar.

## Decisiones de uso

- Al guardar, el diálogo propone la carpeta del documento abierto. Si aún no hay un documento, busca la carpeta Documentos del perfil de Windows. Se puede elegir otro destino.
- El historial de deshacer se limita a la sesión actual. El avance de la previsualización se guarda al usar Ctrl+S y su cambio aislado no genera un aviso al cerrar.
- La carga de las texturas del proyecto comprueba el límite de la GPU y un máximo de 256 MiB por búfer descomprimido. Las fotografías grandes se ajustan al tamaño admitido.
- Para evitar bloqueos, se rechazan configuraciones de paletizado cuya estimación por superficie supera 100.000 cajas por capa.
- Los avisos de Clippy incluyen código sin uso, estilo y oportunidades de simplificación. Se comprobó el grupo de errores de corrección con `-D clippy::correctness`. No se aplicaron reescrituras automáticas masivas.

## Cómo repetir las comprobaciones

Desde la carpeta del proyecto con Rust y las dependencias disponibles en la caché local.

```powershell
cargo test --locked --offline -- --include-ignored
cargo clippy --locked --offline --all-targets -- -D clippy::correctness
cargo build --release --locked --offline
cargo test --release --locked --offline -- --include-ignored --test-threads=1
cargo test --release --locked --offline benchmark_sparse_dielines -- --ignored --nocapture
Get-FileHash -Algorithm SHA256 -LiteralPath .\Troqueles-Vicente-ASTRA.exe
```
