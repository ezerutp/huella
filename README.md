# Huella

Verificador de similitud académica **libre, gratuito y local**, escrito en Rust.

Huella ayuda a estudiantes a revisar su trabajo de investigación (proyecto, tesis, monografía) **antes de entregarlo**: calcula un índice de similitud, resalta las frases que coinciden con otros documentos y dice con qué fuente coinciden.

> **Estado:** en desarrollo temprano. Todavía no hay una versión utilizable.

## Qué hará

- **Índice de similitud** comparando contra un corpus local de tesis y artículos de acceso abierto (repositorios OAI-PMH como ALICIA – CONCYTEC y La Referencia, además de OpenAlex y CORE).
- **Reporte resaltado** por fuente, con vista lado a lado de cada coincidencia.
- **Exclusiones** configurables: citas, bibliografía y coincidencias menores a *N* palabras.
- **Posibles paráfrasis**, detectadas con un modelo local, como indicador aparte del índice.
- **Búsqueda web** opcional de frases poco comunes (SearXNG).
- **Asistente opcional** compatible con la API de OpenAI (DeepSeek por defecto) que explica el reporte y orienta la reescritura. Solo envía los fragmentos marcados y solo si el usuario lo activa.
- Exportar el reporte a **HTML**, **PDF** o a un proyecto **`.huella`** que se reabre sin volver a procesar.

## Qué no es

- No está afiliado a ningún servicio comercial de detección de similitud ni reemplaza sus resultados.
- No puede ver trabajos privados de otros estudiantes que no se hayan publicado; el índice es una **estimación**.
- No es un detector de texto generado por IA ni un parafraseador.

## Privacidad

Los documentos se procesan en tu computadora. El corpus se descarga solo para comparar en local y no se redistribuye.

## Compilar

Requiere Rust 1.85 o superior.

```sh
cargo build --release
./target/release/huella --version
```

## Uso

Leer un documento y ver lo que se detecta en él:

```sh
huella leer proyecto.docx                    # páginas, palabras, citas, bibliografía y avisos
huella leer proyecto.pdf --salida bloques    # cada párrafo con su página, tipo y región
huella leer proyecto.pdf --salida json       # el documento completo en JSON
```

### Corpus de tesis

Huella arma en tu computadora una base de tesis y artículos de educación de acceso abierto,
tomados de repositorios peruanos y latinoamericanos (ALICIA, UCV, ULADECH, UNAP, UPeU, UNSA,
La Referencia, OpenAlex…):

```sh
huella corpus repositorios                         # repositorios conocidos
huella corpus cosechar                             # metadatos, descarga e indexado
huella corpus cosechar --repositorio ucv --max-descargas 500
huella corpus estado                               # documentos, registros y avance
huella corpus pausar                               # desde otra terminal
huella corpus reanudar
huella corpus agregar mis-fuentes/                 # agregar tus propios PDF o DOCX
huella corpus optimizar                            # ordenar el índice (se hace solo al cosechar)
```

La cosecha se puede cortar con Ctrl+C en cualquier momento y sigue donde quedó. Solo guarda
el texto (comprimido) y sus huellas, no los PDF. Se identifica con un User-Agent del
proyecto, espera al menos un segundo entre peticiones a un mismo sitio, respeta `robots.txt`
y no intenta pasar las verificaciones anti-robots: esos ítems quedan como bloqueados. El
corpus es para comparar en local y no se redistribuye.

Por defecto se guarda en la carpeta de datos del usuario (`~/.local/share/huella/corpus.sqlite`
en Linux); `--base` o la variable `HUELLA_CORPUS` usan otro archivo. OpenAlex funciona sin
clave con un cupo diario compartido; con `OPENALEX_API_KEY` usa el tuyo. CORE necesita
`CORE_API_KEY` (gratuita).

### Analizar

Contra el corpus local, o contra una carpeta de tesis o artículos (DOCX, PDF o TXT):

```sh
huella analizar proyecto.docx                     # contra el corpus local
huella analizar proyecto.docx --contra fuentes/
huella analizar proyecto.docx --contra fuentes/ --excluir-citas --excluir-bibliografia --min-palabras 8
huella analizar proyecto.docx --contra fuentes/ --recomendadas --json
```

Muestra el índice de similitud, el desglose por tipo de fuente y las fuentes que más aportan.
Cada palabra se atribuye a una sola fuente, como en Turnitin.

Para ver el reporte completo o guardarlo:

```sh
huella analizar proyecto.docx --contra fuentes/ \
    --html reporte.html --pdf reporte.pdf --guardar analisis.huella
```

- `reporte.html` es un solo archivo que se abre en el navegador, sin conexión: el texto
  resaltado con el color y el número de cada fuente, la lista de fuentes, el porcentaje por
  sección y, al hacer clic en un resaltado, el fragmento de la fuente al lado.
- `reporte.pdf` tiene una portada con el índice, las fuentes y las secciones, y luego el texto
  resaltado.
- `analisis.huella` guarda el análisis completo. Se reabre en cualquier equipo sin las fuentes,
  y con otras exclusiones se recalcula al instante:

```sh
huella abrir analisis.huella
huella abrir analisis.huella --recomendadas --html reporte.html
```

Para PDF usa `pdftotext` (de Poppler) si está instalado, que da mejores resultados; si no, el
extractor interno (`--motor-pdf interno`).

### Calibrar contra Turnitin

Para saber cuánto se parece Huella a Turnitin hace falta un informe real (PDF) del mismo
documento. `herramientas/turnitin.py` lo convierte en un archivo de referencia con el índice,
las fuentes y cada frase marcada (necesita poppler, `tesseract` con el idioma español y
Pillow):

```sh
herramientas/turnitin.py informe.pdf trabajo.docx > trabajo.turnitin.json
huella calibrar trabajo.turnitin.json                 # recall, precisión y diferencia de índice
huella calibrar *.turnitin.json --barrido             # prueba valores de k, w y frases comunes
huella calibrar *.turnitin.json --guardar             # guarda la diferencia media
```

Con una diferencia guardada, `huella analizar` agrega una línea "Turnitin est." con el índice
que daría Turnitin según esa medición. Depende del corpus: conviene volver a medir cuando crece.

El recall "alcanzable" cuenta solo lo que Turnitin encontró en dominios que están en el
corpus: lo demás (trabajos de estudiantes, sitios que no se cosechan) Huella no lo puede ver.
Los informes y documentos son privados: guárdalos fuera del repositorio.

## Estructura

| Crate | Responsabilidad |
|---|---|
| `huella-texto` | Lectura de DOCX y PDF, normalización y segmentación |
| `huella-motor` | Huellas, coincidencias, exclusiones e índice |
| `huella-corpus` | Cosecha de repositorios, descargas y almacenamiento |
| `huella-web` | Búsqueda de frases en la web |
| `huella-ia` | Paráfrasis y asistente opcional |
| `huella-reporte` | Reportes HTML/PDF y archivos `.huella` |
| `huella-cli` | Línea de comandos (`huella`) |
| `huella-gui` | Aplicación de escritorio |

## Licencia

Disponible bajo [MIT](LICENSE-MIT) o [Apache 2.0](LICENSE-APACHE), a tu elección.
