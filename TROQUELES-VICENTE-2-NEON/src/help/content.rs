use super::Page::{self, *};
use crate::app::Tool;

pub(super) struct Group {
    pub title: &'static str,
    pub rows: &'static [(&'static str, &'static str)],
}

pub(super) const KEYS: &[Group] = &[
    Group { title: "Archivo e historial", rows: &[
        ("Ctrl+N", "Nuevo archivo en una pestaña en blanco."),
        ("Ctrl+F", "Buscar troqueles DWG. Los relojes muestran los últimos 10 archivos abiertos, incluso sin cambios."),
        ("Ctrl+O", "Abrir un proyecto, AI, PDF, SVG, DXF, DWG o CIM en otra pestaña."),
        ("Ctrl+< / Ctrl+Tab", "Pasar al siguiente proyecto abierto."),
        ("Ctrl+W", "Confirmar el cierre del documento activo."),
        ("Ctrl+Q", "Salir de la aplicación. Enter acepta y Esc cancela."),
        ("Ctrl+S", "Actualizar el proyecto abierto. Elige un destino la primera vez si es nuevo o importado. Usa Guardar como… para cambiar de nombre."),
        ("Ctrl+P", "Imprimir el diseño."),
        ("Ctrl+Z", "Deshacer el último cambio."),
        ("Ctrl+Y / Ctrl+Shift+Z", "Rehacer el cambio que acabas de deshacer."),
        ("Flechas / Tab / Enter", "En Guardar y Recientes, recorre la lista y confirma con Enter."),
    ]},
    Group { title: "Vista y navegación", rows: &[
        ("Q", "Encuadrar todo. En vista dividida, apunta al panel 2D o 3D que quieras ajustar."),
        ("P", "Centrar la vista en el puntero sin cambiar el zoom."),
        ("Z / Shift+Z", "Acercar o alejar la zona que señalas."),
        ("Rueda", "Acercar o alejar. En Estrella cambia las puntas y en Array ajusta las copias."),
        ("Botón derecho", "Arrastra para desplazar la vista. En 2D, un clic suelta el trazo o la herramienta."),
        ("Esc", "Cancelar la operación en curso o cerrar la ayuda."),
    ]},
    Group { title: "Selección y portapapeles", rows: &[
        ("V", "Seleccionar con un clic o un cuadro. Pulsa sobre un vértice seleccionado para moverlo."),
        ("Espacio", "En Seleccionar, alterna entre añadir y quitar. En Guía y Espejo cambia el eje. En Tangente cambia el modo."),
        ("Ctrl+A", "Seleccionar todo el dibujo."),
        ("Tab", "Con Seleccionar activo, alternar entre corte azul y hendido rojo para el próximo trazo."),
        ("Ctrl+G / Ctrl+Shift+G", "Agrupar dos o más trazos o desagrupar la selección."),
        ("Ctrl+C / Ctrl+X", "Copiar o cortar la selección. Haz clic en el punto que servirá de referencia."),
        ("Ctrl+V", "Pegar. Acerca la referencia al destino y haz clic para fijar la copia."),
        ("Ctrl+Espacio", "Cambiar el cuadrante de pegado. También puedes pulsar la rueda mientras pegas."),
        ("Enter", "Con una selección en V, abrir el desplazamiento exacto en X e Y."),
    ]},
    Group { title: "Dibujo y formas", rows: &[
        ("L / L ×2", "Trazar líneas encadenadas o convertir la recta cercana en una curva con manejadores."),
        ("L y luego Shift+P", "Sacar una perpendicular desde el trazo más cercano. Escribe la longitud y pulsa Enter."),
        ("Shift / Clic rueda", "En Línea, mantener Shift o pulsar la rueda para trazar en horizontal o vertical."),
        ("C / C ×2", "Rectángulo o círculo. Indica una esquina o el centro y después el tamaño."),
        ("C ×3 / C ×4", "Triángulo o estrella. Mantén Shift para un triángulo equilátero."),
        ("N / N ×2 / N ×3", "Dibujar con Lápiz, suavizar el trazo cercano y cerrarlo. Enter confirma."),
        ("W / W ×2 / W ×3", "Mediatriz entre dos líneas como guía, corte o hendido."),
        ("A", "Añadir texto con un clic o editar una etiqueta existente."),
        ("Alt + arrastrar", "En Pluma, mover un manejador de la curva sin arrastrar el opuesto."),
    ]},
    Group { title: "Mover, copiar y transformar", rows: &[
        ("G / G ×2 / G ×3", "Sobre un trazo suelto, moverlo entero, mover el extremo próximo o prolongarlo sin cambiar su dirección."),
        ("Clic rueda", "Al mover un trazo, activar Paralelo. Con varios elementos, limitar el movimiento a horizontal o vertical."),
        ("Ctrl+Shift+S", "En Mover, repetir el último desplazamiento o copia una vez por clic, con la misma distancia y dirección. En Línea, alternar los manejadores de curva. Tras un paralelo, repetir la distancia."),
        ("Shift+M", "Estirar por ventana. Los extremos que queden fuera del cuadro se mantienen fijos."),
        ("S / S ×2", "Escalar o alargar y acortar una línea en su propia dirección."),
        ("O / Espacio", "Activar Espejo y cambiar entre eje vertical y horizontal. También puedes escribir un ángulo."),
        ("R / R ×2", "Rotar o crear una matriz de copias (Array). Marca el centro y ajusta las copias con la rueda."),
        ("Ctrl / Shift", "Al rotar con R, ajustar el ángulo en pasos de 5° o de 1°, respectivamente."),
    ]},
    Group { title: "Recorte y borrado", rows: &[
        ("T", "Trim inmediato. Apunta entre dos cruces para quitar ese tramo. Sin cruces puedes borrar el vector entero."),
        ("F", "Extender o contraer a ambos lados del puntero. Sin tope, el extremo libre puede prolongarse hasta 50 m."),
        ("I", "En 2D, unir dos trazos abiertos por intersección. Haz clic cerca de cada uno."),
        ("D / Supr", "Borrar la selección. Sin selección, D borra la figura o cadena completa que señalas."),
        ("E", "Borrado parcial. Arrastra un cuadro para quitar solo la parte interior."),
    ]},
    Group { title: "Medidas y cotas", rows: &[
        ("F1", "Activar Ancho cuando hay medidas paramétricas disponibles."),
        ("Tab / Shift+Tab", "En los campos de medidas, avanzar o retroceder entre Ancho, Largo y Alto. Enter aplica los valores."),
        ("M", "Acotar. Cada pulsación cambia de modo. Empieza en Ortogonal y sigue por Paralelas, Radio, Diámetro, Ángulo, Punto a punto, X e Y."),
        ("AltGr+G", "Mover la cota más cercana en paralelo. Fija con clic o Enter."),
        ("Shift+N", "Mover solo el número de la cota más cercana. Haz clic para colocarlo."),
    ]},
    Group { title: "Vista 3D y animación", rows: &[
        ("Arrastrar en 3D", "Con el botón izquierdo orbitas alrededor de la caja. Con el derecho o central desplazas la vista."),
        ("Doble clic", "Centrar la vista 3D."),
        ("K / I", "Con pistas de plegado, insertar una clave del ángulo actual en la pista seleccionada. Para usar I, apunta al 3D."),
        ("Supr", "Con un fotograma clave seleccionado, eliminar esa clave."),
    ]},
];

pub(super) enum Picture {
    Tool(Tool),
    BoxPlan,
    Radius,
    Trim,
    Pallet,
    Timeline,
}

pub(super) struct Lesson {
    pub page: Page,
    pub picture: Picture,
    pub title: &'static str,
    pub steps: &'static [&'static str],
    pub tip: &'static str,
}

use Picture::{BoxPlan, Pallet, Radius, Timeline, Tool as Icon, Trim};

pub(super) const LESSONS: &[Lesson] = &[
    Lesson { page: Examples, picture: BoxPlan, title: "Tu primera caja B1 en tres medidas",
        steps: &[
            "Guarda el trabajo abierto con Ctrl+S y pulsa el icono de la caja B1 en la barra superior.",
            "Escribe 200 300 150 y pulsa Enter. Son el ancho, el largo y el alto en milímetros, en ese orden.",
            "Pulsa Q para ver el desarrollo completo. Localiza la pestaña de pegado a la izquierda y las cuatro caras del cuerpo.",
        ], tip: "El pliego mide 1032 × 350 mm. Los 32 mm adicionales corresponden a la pestaña de pegado." },
    Lesson { page: Examples, picture: Radius, title: "Un rectángulo de 120 × 80 mm con esquinas R5",
        steps: &[
            "Pulsa V y luego C. Marca la primera esquina, escribe 120 80 en el campo X Y y pulsa Enter.",
            "Vuelve a V y acerca el puntero a cada esquina. Selecciona los cuatro controles amarillos con clics sucesivos.",
            "En Opciones elige Radio, escribe 5 y pulsa Enter. Mide un arco con M en modo Radio.",
        ], tip: "Para crear un chaflán en vez de un arco, pulsa la rueda sobre el control y elige Chaflán 45°." },
    Lesson { page: Examples, picture: Icon(Tool::Select), title: "Desplazar una ventana exactamente 12,5 mm",
        steps: &[
            "Pulsa V y selecciona todos los trazos de la ventana con un cuadro.",
            "Pulsa Enter para activar Desplazar X Y (mm) en la barra inferior. Escribe 12,5 0 y confirma con Enter.",
        ], tip: "La ventana se mueve a la derecha y conserva su altura. Prueba -12,5 0 para volver al origen." },
    Lesson { page: Examples, picture: Trim, title: "Abrir un hueco entre dos cruces",
        steps: &[
            "Con L dibuja una recta horizontal y dos verticales que la crucen. Termina cada línea con clic derecho.",
            "Sitúa el puntero sobre la horizontal, entre las dos verticales, y pulsa T una sola vez.",
        ], tip: "Deben quedar los dos extremos. T recorta al pulsar la tecla. Si falta toda la línea, deshaz con Ctrl+Z y comprueba los cruces." },
    Lesson { page: Examples, picture: Timeline, title: "Plegar una solapa de 0° a 90°",
        steps: &[
            "En 2D + 3D, activa 3D y elige Apoyo en la cara que debe quedar fija. En Orden de doblado, pulsa el eje de una solapa.",
            "En el primer fotograma, ajusta el ángulo a 0° y pulsa K al salir del campo.",
            "Avanza hasta el fotograma 20, ajusta a 90° y pulsa K. Recorre la línea de tiempo para ver el giro.",
        ], tip: "Si la solapa entra hacia dentro cuando debería salir, prueba con -90° en la segunda clave." },
    Lesson { page: Examples, picture: Pallet, title: "Encajar 16 cajas en un palé europeo",
        steps: &[
            "En un plano vacío dibuja con C un rectángulo de 300 200 mm. Con V selecciona sus cuatro lados.",
            "Abre Paletizado y pulsa Palé Europeo (1200×800). Comprueba el número de unidades por capa.",
        ], tip: "Entran 4 columnas de 300 mm por 4 filas de 200 mm, es decir, 16 cajas y un 100 % de ocupación teórica." },

    Lesson { page: Drawing, picture: BoxPlan, title: "De la Biblioteca al plano a medida",
        steps: &[
            "Elige la familia en la barra superior y un modelo en la Biblioteca derecha. Puedes partir de un estuche, una caja o una bandeja.",
            "Cuando veas las medidas arriba a la izquierda, pulsa F1. Edita Ancho, avanza con Tab a Largo y, si está disponible, a Alto. Confirma con Enter.",
        ], tip: "Comprueba las medidas de la base y las del pliego por separado. Las solapas aumentan el tamaño del desarrollo." },
    Lesson { page: Drawing, picture: Icon(Tool::Select), title: "Proteger el dibujo con las cuatro capas",
        steps: &[
            "En 2D, abre el panel izquierdo. Troquel contiene los trazos y las guías. Cotas reúne las medidas manuales y automáticas.",
            "Bloquea Troquel para trabajar sobre la gráfica sin mover una línea. Arte Final contiene la impresión y el fondo. Apuntes guarda las indicaciones que dibujas o escribes en Textura.",
            "Para revisar la impresión limpia, oculta Apuntes y Cotas. Vaciar borra el contenido de una capa tras pedir confirmación.",
        ], tip: "Si una herramienta no responde, comprueba el ojo y el candado de su capa. Para exportar SVG o DXF, deja Troquel visible." },
    Lesson { page: Drawing, picture: BoxPlan, title: "Ajustar las solapas y los retranqueos de una B1",
        steps: &[
            "Con una B1 abierta, busca Solapas-Peq-Est en Cambiar piezas. Prueba 2 mm en Por cada lado. Cada una de las cuatro solapas pequeñas pierde 4 mm de ancho.",
            "En Retranqueos, usa Hendidos hacia fuera para desplazar los pliegues de las caras largas. Recorte por extremo acorta la primera y la última cara.",
        ], tip: "Amplía una ranura con Z y comprueba que el hendido llega al corte redondeado. Pulsa Q para ver el conjunto." },
    Lesson { page: Drawing, picture: Icon(Tool::Paint), title: "Distinguir corte, hendido y guía",
        steps: &[
            "Usa azul para los bordes que se cortan y rojo para las bisagras que se doblan. Con V, Tab cambia el color del próximo trazo.",
            "Elige un color arriba y haz clic o arrastra un cuadro para pintar. Ctrl+clic pinta un segmento y Shift+clic recorre la cadena. Suelta el color con Esc o clic derecho.",
        ], tip: "Para marcar una referencia auxiliar usa Guía. Espacio alterna entre horizontal y vertical." },
    Lesson { page: Drawing, picture: Icon(Tool::Dimension), title: "Medir sin llenar el plano de cotas",
        steps: &[
            "Activa Acotar con M y pasa por una cara para consultar las cotas virtuales rosas. Pulsa M de nuevo para cambiar de modo.",
            "Para conservar las auto-cotas visibles como editables, pulsa Seleccionar cotas. En Principales verás las medidas principales de la caja.",
        ], tip: "Si dos cifras se pisan, apunta a una y pulsa Shift+N. Mueve la etiqueta sin desplazar la línea de cota." },
    Lesson { page: Drawing, picture: Icon(Tool::Mediatriz), title: "Centrar un hendido y repetir un contorno",
        steps: &[
            "Selecciona dos bordes con V. Pulsa W tres veces y haz clic para colocar el hendido intermedio.",
            "Para crear un borde paralelo, elige Contorno y pulsa dentro de una figura cerrada. Señala el lado, escribe la distancia y confirma con Enter.",
        ], tip: "Selecciona los dos bordes antes de usar W si hay otros trazos entre ellos. Para repetir un paralelo usa Ctrl+Shift+S." },
    Lesson { page: Drawing, picture: Icon(Tool::Pen), title: "Curvas suaves y tangencias",
        steps: &[
            "Con Pluma, haz clic para marcar una esquina o arrastra para formar una curva Bézier. Termina con Enter.",
            "Para redondear una transición precisa, en Tangente elige Círculo, marca dos trazos, escribe el radio y pulsa Enter.",
        ], tip: "Si ya tienes una recta, señala el trazo y pulsa L dos veces desde Seleccionar para sacar sus manejadores." },
    Lesson { page: Drawing, picture: Icon(Tool::Align), title: "Alinear, repartir y transformar",
        steps: &[
            "Selecciona dos piezas y abre Centrado. Elige un borde o un centro común. Con tres o más piezas puedes repartirlas a intervalos iguales.",
            "En Transformar, arrastra un tirador con Shift para conservar la proporción. Arrastra desde el interior para mover el conjunto.",
        ], tip: "Agrupa con Ctrl+G los trazos de cada motivo antes de repartir varias copias." },
    Lesson { page: Drawing, picture: Icon(Tool::Stamp), title: "Cambiar piezas y reutilizar estampas",
        steps: &[
            "En Cambiar piezas, a la izquierda, señala el área del plano y elige una variante como Asa, Ventanas, Muesca para el dedo o Tira de apertura.",
            "Para reutilizar un dibujo completo, abre Estampas y pulsa Añadir. Haz clic para colocarla. Borrar quita la estampa seleccionada de la galería y conserva las copias del lienzo.",
        ], tip: "En Tira de apertura, selecciona caras contiguas con varios clics. Elige la orientación y ajusta el ancho, los cortes y los espacios antes de pulsar Aplicar." },
    Lesson { page: Drawing, picture: Icon(Tool::Doctor), title: "Cuando una cara no se cierra",
        steps: &[
            "Amplía la esquina con Z. Si los extremos no se tocan, pulsa I en 2D y señala los dos trazos abiertos.",
            "Guarda una copia antes de usar Doctor. Limpiar solapadas elimina líneas superpuestas. El dibujante vuelve a clasificar los cortes y hendidos.",
        ], tip: "Revisa los colores después de usar El dibujante. Comprueba las caras y bisagras que indica la barra de estado." },

    Lesson { page: Folding, picture: Icon(Tool::View3D), title: "Qué cara se queda en el suelo",
        steps: &[
            "Cambia a 2D + 3D y pulsa la tarjeta 3D. En Opciones usa Elegir Base para identificar la cara de referencia del plano.",
            "Pulsa Apoyo y señala la cara que debe permanecer fija en el montaje. Arrastra el fondo del visor para mirar debajo.",
        ], tip: "Si una solapa no gira, comprueba que comparte un hendido rojo con otra cara y que no es el propio apoyo." },
    Lesson { page: Folding, picture: Timeline, title: "Controlar el orden de doblado",
        steps: &[
            "En Orden de doblado pulsa un eje o una cara en el visor. Gira con el manipulador o introduce los grados en el campo del ángulo.",
            "Selecciona la pista y el fotograma. K guarda una clave. Desplaza las claves en el tiempo para adelantar una solapa o retrasar otra.",
        ], tip: "Para que dos solapas se plieguen juntas, usa los mismos fotogramas de inicio y fin en ambas pistas." },
    Lesson { page: Folding, picture: Icon(Tool::Texture), title: "Ajustar una textura al cartón",
        steps: &[
            "Abre Textura y pulsa Añadir imagen para colocar un PNG o JPG. En Ajustar mueve, escala y gira la gráfica.",
            "Alinea primero un extremo del diseño y después el opuesto. Comprueba en 3D el sentido de lectura de la tapa y el frontal.",
        ], tip: "Usa Multiplicar para ver el tono del cartón bajo la tinta. Si el texto aparece invertido, revisa Espejar." },
    Lesson { page: Folding, picture: Icon(Tool::Transform), title: "Colocar la tapa y el fondo por separado",
        steps: &[
            "En el visor activa Colocar 3D y selecciona una pieza independiente. Arrastra para moverla o pulsa Shift mientras arrastras para girarla en Z.",
            "En la ventana de Colocar 3D puedes escribir los desplazamientos en mm y los giros en grados para cada eje.",
        ], tip: "Arrastra el fondo vacío para orbitar. La posición de las piezas en la escena conserva el plano 2D." },

    Lesson { page: Folding, picture: Icon(Tool::View3D), title: "Mostrar dos posiciones en un JPG",
        steps: &[
            "Monta el estuche y pulsa 3D y + Instancia. El original y la copia comparten el plano y la impresión.",
            "Elige Copia y cambia su Apoyo. Con Doblado manual selecciona el hendido de la tapa y gira el control del ángulo.",
            "Usa Alinear para separar las dos posiciones según tu vista. En Guardar 3D (.jpg) encuadra ambas.",
        ], tip: "Elige Original o Copia antes de modificar un pliegue. Colocar 3D te permite ajustar su posición." },
    Lesson { page: Delivery, picture: Icon(Tool::View3D), title: "Galería de renders",
        steps: &[
            "Orienta el frente hacia ti. Abre Galería y pulsa Generar 4 vistas para crear la frontal, los dos laterales y la trasera.",
            "Selecciona una miniatura para cambiar el nombre, guardar el JPG o quitar la imagen del proyecto.",
        ], tip: "Los JPG del render 3D también se añaden a la galería. Guarda con Ctrl+S para incluirlos en el JSON." },
    Lesson { page: Delivery, picture: Icon(Tool::Texture), title: "Abrir un AI o PDF por capas",
        steps: &[
            "Pulsa Ctrl+O y abre el archivo. Elige la mesa de trabajo o página y la capa que contiene solo el troquel. Pulsa Importar.",
            "Las demás capas visibles forman la gráfica. En Capas AI o Capas PDF elige cuáles mostrar y actualiza la textura desde el original.",
        ], tip: "Si el troquel aparece impreso sobre la caja, revisa las capas visibles. Si el PDF está acoplado, pide una versión con capas separadas." },
    Lesson { page: Delivery, picture: BoxPlan, title: "Recuperar vectores de CimPACK",
        steps: &[
            "Pulsa CIM junto a la carpeta o arrastra un archivo .cim. El CAD lee los cortes y hendidos en milímetros. Guarda el proyecto con Ctrl+S.",
            "En Capas, activa el ojo de las capas Aux para ver la madera, los recortes y las anotaciones. Pulsa Q para encuadrar lo visible.",
        ], tip: "Antes de cortar, oculta los auxiliares y comprueba la escala. Algunas leyendas y letras usan los mismos códigos que el corte o el hendido." },
    Lesson { page: Delivery, picture: BoxPlan, title: "Preparar el tablero y el archivo de corte",
        steps: &[
            "La tarjeta Troquel añade la madera con esquinas R10, asa superior y taco de pinza. Las cotas generales miden el dibujo sin el tablero.",
            "En Guardar elige SVG o DXF para entregar vectores a escala 1:1 en mm. Para el plóter tienes también el botón de preparación DXF.",
        ], tip: "Antes de entregar, abre la exportación y mide una distancia conocida. Para imprimir a tamaño real elige PDF 1:1 en vez de ajustar a A4." },
    Lesson { page: Delivery, picture: Pallet, title: "Comparar dos disposiciones de paletizado",
        steps: &[
            "Selecciona la huella de la caja cerrada o introduce Ancho y Largo en Paletizado. Elige el palé europeo o americano.",
            "Calcular usa las medidas. Recalcular recorre las alternativas con giros de 0° y 90°. Pulsa Fijar para conservar el resultado y colocar otro al lado.",
        ], tip: "Si el resultado no coincide, revisa la selección. Un rectángulo seleccionado tiene prioridad sobre los campos manuales." },
    Lesson { page: Delivery, picture: Icon(Tool::View3D), title: "Guardar el proyecto y compartir el montaje",
        steps: &[
            "Usa Ctrl+S para guardar el proyecto editable .tv2.json con diseño, plegado y gráfica. Para una revisión en papel elige PDF.",
            "En Guardar, elige GLB para entregar el modelo 3D, Blender para una escena editable o JPG para encuadrar una imagen del visor.",
            "Si el diseño puede ser público, usa Subir a Visor Web (GitHub) y comparte el enlace y la clave cuando termine la publicación.",
        ], tip: "La clave del visor identifica el archivo público. Para trabajos confidenciales, guarda el GLB local y compártelo por un canal privado." },
];
