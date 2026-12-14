# Huella

Verificador de similitud académica **libre, gratuito y local**, escrito en Rust.

Huella ayuda a estudiantes a revisar su trabajo de investigación (proyecto, tesis, monografía) **antes de entregarlo**: calcula un índice de similitud, resalta las frases que coinciden con otros documentos y dice con qué fuente coinciden.

![Reporte de similitud](assets/capturas/reporte.png)

## Qué hace

- **Índice de similitud** comparando contra un corpus local de tesis y artículos de acceso abierto (repositorios OAI-PMH como ALICIA – CONCYTEC y La Referencia, además de OpenAlex y CORE).
- **Reporte resaltado** por fuente, con vista lado a lado de cada coincidencia.
- **Exclusiones** configurables: citas, bibliografía y coincidencias menores a *N* palabras.
- **Posibles paráfrasis**, confirmadas por un modelo de lenguaje por API (DeepSeek por defecto), como indicador aparte del índice.
- **Búsqueda web** opcional de frases poco comunes, con tu propia instancia de SearXNG.
- **Asistente IA opcional** (DeepSeek por defecto, o cualquier API compatible con la de OpenAI) que explica el reporte por secciones y orienta la revisión de cada fragmento, sin escribir por el estudiante. Solo envía los fragmentos que coinciden, y solo cuando el usuario lo pide.
- **Escritura con IA (opcional):** el mismo modelo estima, párrafo por párrafo, si el cuerpo del documento parece escrito con IA; el porcentaje aparece aparte del índice y los párrafos marcados se ven en amarillo.
- **Reescribir párrafos desde el reporte**, a mano o pidiendo una propuesta de paráfrasis al mismo modelo, que conserva las citas y avisa si todavía repite frases de una fuente. Después se reanaliza y se exporta una **copia del DOCX** con los párrafos cambiados y el formato de cada párrafo.
- Exportar el reporte a **HTML**, **PDF** o a un proyecto **`.huella`** que se reabre sin volver a procesar.

## Límites

- **El índice es una estimación.** Huella compara contra lo que tiene en su corpus y, si la
  activas, contra lo que encuentra en la web. Turnitin además guarda los trabajos que otros
  estudiantes entregaron antes en su plataforma, que no son públicos: Huella no puede verlos,
  así que el índice real puede salir **más alto**. Calibrar con informes reales (ver más abajo)
  acerca el estimado, pero no lo vuelve exacto.
- **La web no es toda la web.** La búsqueda usa buscadores gratuitos a través de SearXNG y no
  encuentra todo lo que encuentra el índice propio de Turnitin.
- **La paráfrasis y el asistente pueden equivocarse.** Son alertas y orientación de un modelo
  de lenguaje, no un veredicto.
- **Una paráfrasis no reemplaza a la cita.** La propuesta de la IA cambia la redacción y
  conserva las referencias, pero si la idea es de un autor, va citada aunque se diga con otras
  palabras. Revisa cada propuesta antes de usarla: el trabajo y su contenido son tuyos.
- No está afiliado a ningún servicio comercial de detección de similitud ni reemplaza sus resultados.
- **La detección de escritura con IA es una estimación, no una prueba.** Ningún detector es
  confiable: la redacción académica formal puede salir marcada aunque la haya escrito una
  persona, y un texto de IA retocado puede pasar. No suma al índice y no coincide con el
  indicador de IA de Turnitin.
- La paráfrasis con IA es opcional, párrafo por párrafo y a pedido: nunca reescribe el
  documento por su cuenta.

## Privacidad

Los documentos se procesan en tu computadora. El corpus se descarga solo para comparar en local y no se redistribuye.

Solo salen de tu equipo, y solo si activas cada opción: las frases que se buscan en la web
(hacia tu propia instancia de SearXNG) y los fragmentos que coinciden, que se envían al modelo
de lenguaje para la paráfrasis o el asistente. Al pedir que la IA reescriba un párrafo se envían
ese párrafo y el texto de sus fuentes. La detección de escritura con IA, si la pides, envía los
párrafos del cuerpo (sin carátula, títulos, citas en bloque, bibliografía ni anexos); antes de
enviarlos Huella dice cuántos son y a qué modelo van.

## Instalar

Descarga la última versión desde [Releases](https://github.com/ezerutp/huella/releases). Por
ahora hay paquetes para Linux x86_64; en Windows y macOS se puede [compilar](#compilar).

**Fedora, RHEL, openSUSE** (paquete `.rpm`):

```sh
sudo dnf install ./huella-0.1.0-1.x86_64.rpm
```

Queda en el menú de aplicaciones como *Huella*, y en la terminal como `huella`.

**Cualquier otra distro** (Ubuntu 22.04 o más nueva, Debian 12, Arch…), con el `.tar.gz`:

```sh
tar xzf huella-0.1.0-linux-x86_64.tar.gz
cd huella-0.1.0-linux-x86_64
./huella-gui                       # aplicación de escritorio
./huella --help                    # línea de comandos
```

Para tenerlos a mano, copia `huella` y `huella-gui` a `~/.local/bin/`.

Opcional: con `pdftotext` (paquete `poppler-utils`) los PDF se leen mejor.

## Primeros pasos

1. **Arma el corpus.** Abre Huella, ve a *Corpus* y pulsa *Actualizar corpus*. Descarga tesis
   y artículos de educación de acceso abierto y los indexa en tu equipo. La primera vez tarda
   (cientos de documentos); se puede pausar y seguir otro día, y el corpus ya sirve mientras
   crece.

   ![Corpus](assets/capturas/corpus.png)

2. **Analiza tu documento.** En *Analizar*, arrastra tu DOCX o PDF, revisa las exclusiones
   (citas, bibliografía, carátula, coincidencias cortas) y pulsa *Analizar documento*.

   ![Analizar](assets/capturas/analizar.png)

3. **Revisa el reporte.** Cada coincidencia aparece resaltada con el color de su fuente; al
   hacer clic ves el texto de la fuente al lado. *Exportar* lo guarda en HTML, PDF o `.huella`.

4. **Opcional: pide orientación al asistente.** Con una clave de DeepSeek (ver abajo), la
   pantalla *Asistente IA* te dice qué secciones pesan más en el índice y qué hacer con cada
   fragmento. Antes de enviar te muestra exactamente qué se manda.

   ![Asistente IA](assets/capturas/asistente.png)

### Clave de DeepSeek (paráfrasis y asistente)

La búsqueda de paráfrasis y el asistente usan un modelo de lenguaje por API. Todo lo demás
funciona sin clave y sin enviar nada.

1. Crea una cuenta en <https://platform.deepseek.com>.
2. En *Top up*, recarga saldo: la API es de pago por uso. Un análisis con asistente usa unos
   15 000 tokens, unos pocos centavos de dólar como mucho (revisa los precios vigentes en
   su página).
3. En *API keys*, crea una clave (empieza con `sk-`) y cópiala.
4. En Huella, ve a *Ajustes → Modelo de lenguaje*, pégala, pulsa *Guardar* y luego *Probar*.
   Se guarda en el llavero del sistema, no en un archivo.

En la línea de comandos se usa la variable `DEEPSEEK_API_KEY`. También sirve cualquier API
compatible con la de OpenAI, o un modelo en tu equipo con Ollama (ver [Paráfrasis](#paráfrasis)).

### Búsqueda web

Necesita una instancia de SearXNG en tu equipo; los pasos están en
[Buscar en la web](#buscar-en-la-web).

## Compilar

Requiere Rust 1.88 o superior.

```sh
cargo build --release
./target/release/huella --version     # línea de comandos
./target/release/huella-gui           # aplicación de escritorio
```

En Linux, el diálogo para elegir archivos usa el portal de escritorio (`xdg-desktop-portal`, que ya traen GNOME y KDE).

## Aplicación de escritorio

`huella-gui` hace lo mismo que la línea de comandos sin usar la terminal:

- **Analizar:** arrastra tu documento (DOCX, PDF con texto o TXT) o haz clic para elegirlo, revisa
  las exclusiones (citas, bibliografía, carátula, coincidencias cortas) y pulsa *Analizar documento*.
  Puedes sumar una carpeta con tus propias fuentes además del corpus y activar la *búsqueda web*.
- **Reporte:** el texto con cada coincidencia resaltada y numerada por fuente. Al hacer clic en
  una se abre la comparación lado a lado con el texto de la fuente. A la derecha están el índice,
  el estimado de Turnitin (si calibraste), el reparto por tipo de fuente, un simulador de
  exclusiones que recalcula sin volver a analizar y la lista de fuentes; al hacer clic en una,
  solo se resalta esa. *Exportar* guarda el reporte en HTML, PDF o `.huella`.
- **Escritura con IA:** en el resumen, *Escritura con IA → Analizar* muestra qué se envía y,
  al aceptar, el modelo evalúa cada párrafo del cuerpo (los de menos de 30 palabras no). Al
  hacer clic en esa fila el documento muestra solo los párrafos marcados, en amarillo y con su
  probabilidad; las marcas de las fuentes se ocultan para que no se mezclen. Al pasar el mouse
  se ve el motivo, y al hacer clic se abre el párrafo para reescribirlo. Se guarda en el
  `.huella`.
- **Reescribir un párrafo:** en la comparación de una coincidencia, *Editar párrafo* abre el
  párrafo para cambiarlo a mano y *Parafrasear con IA* pide además una propuesta al modelo, que
  se puede corregir antes de aplicarla. Mientras escribes, Huella avisa si se perdió una cita
  «(Autor, año)», si cambió una cita textual o si el texto todavía repite ocho o más palabras
  seguidas de una fuente. Los párrafos cambiados se ven en verde hasta que *Reanalizar* calcula
  el nuevo índice; *Exportar DOCX revisado* guarda una copia del documento original con esos
  párrafos reemplazados (el original no se toca). Los cambios se guardan en el `.huella`.
- **Corpus:** cuántos documentos tienes, el estado de cada repositorio y los trabajos en segundo
  plano. *Actualizar corpus* cosecha lo nuevo (se puede pausar, reanudar o detener) y *Añadir
  fuentes* indexa los documentos de una carpeta.
- **Asistente IA:** muestra qué se va a enviar (secciones, fragmentos y cuántas palabras) y,
  al pedirlo, explica el reporte por secciones y orienta cada fragmento. La respuesta se guarda
  con el análisis.
- **Ajustes:** los parámetros del motor, la calibración contra Turnitin, la búsqueda web
  (dirección de SearXNG, con un botón para probarla), el modelo de lenguaje (dirección, modelo y
  clave, que se guarda en el llavero del sistema) y dónde se guardan el corpus y los análisis.

Cada análisis se guarda solo como `.huella` y aparece en *Recientes*, en la barra lateral. Un
`.huella` también se abre arrastrándolo a la ventana, con *Abrir archivo .huella…* o pasándolo
como argumento: `huella-gui informe.huella`.

La configuración vive en `gui.toml`, en la carpeta de configuración del sistema
(`~/.config/huella/` en Linux), y los análisis en la carpeta de datos (`~/.local/share/huella/analisis/`).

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

### Buscar en la web

Lo que no está en los repositorios (Slideshare, Scribd, Docplayer, blogs, páginas de UGEL) se
busca en la web:

1. Huella elige hasta 40 frases del documento que el corpus no explica, repartidas por todo el
   texto. Da prioridad a las citas textuales y a las oraciones de párrafos que ya tienen
   coincidencias, porque las oraciones propias del estudiante no están en ninguna parte.
2. Busca cada frase entre comillas en tu propia instancia de [SearXNG](https://docs.searxng.org/).
   Solo se envían esas frases, nunca el documento. Las búsquedas quedan guardadas 30 días y no
   se repiten.
3. Descarga las páginas que contienen más frases y las guarda en el corpus como fuentes de tipo
   Internet. Usa el mismo cliente que la cosecha: respeta `robots.txt` y no intenta pasar las
   verificaciones anti-robots.
4. Compara otra vez con el motor exacto: la web solo propone candidatas, el índice sale de la
   comparación palabra por palabra.

Para levantar SearXNG en tu equipo, con Docker o Podman y los archivos de
[`herramientas/searxng/`](herramientas/searxng) (si instalaste un paquete, descárgalos del
repositorio):

```sh
cd herramientas/searxng
SEARXNG_SECRET=$(openssl rand -hex 32) docker compose up -d   # queda en http://localhost:8888
```

La configuración de `herramientas/searxng/settings.yml` activa la API JSON y deja los
buscadores que respetan las comillas; Google, Qwant y DuckDuckGo suelen bloquear a SearXNG.

```sh
huella analizar proyecto.docx --web
huella analizar proyecto.docx --web --searxng http://otra-maquina:8888 --max-frases 60
```

Otra dirección también se puede poner en `HUELLA_SEARXNG`. Las búsquedas usan buscadores
gratuitos, así que no encuentran todo lo que encuentra Turnitin (que tiene su propio índice de
la web), pero suman las fuentes web más visibles.

### Paráfrasis

Una paráfrasis dice lo mismo que la fuente con otras palabras, así que la comparación palabra
por palabra no la encuentra. Huella la busca en dos pasos:

1. **En tu equipo, sin red:** parte el documento en pasajes de unas pocas oraciones (los que ya
   coinciden literalmente se saltan) y busca en todo el corpus los párrafos que comparten más
   palabras poco comunes con cada uno. Para eso arma, la primera vez, un índice de párrafos
   dentro del corpus (SQLite FTS5; unos 28 MB por cada 700 tesis).
2. **Con un modelo de lenguaje por API:** envía solo esos pares de pasajes (en un proyecto
   típico, unas pocas miles de palabras) y el modelo decide si cada uno es paráfrasis, con qué
   confianza y por qué.

El resultado aparece en la pestaña *Paráfrasis* del reporte (y en el HTML), cada pasaje al lado
del de la fuente. **No suma al índice**: es una alerta para revisar, y el modelo puede
equivocarse. Las instrucciones que recibe el modelo están en
`crates/huella-ia/prompts/parafrasis.md`.

Funciona con cualquier API compatible con la de OpenAI. Por defecto usa DeepSeek
(`deepseek-chat`), que necesita una clave de <https://platform.deepseek.com>:

```sh
export DEEPSEEK_API_KEY=sk-...
huella analizar proyecto.docx --parafrasis

# Otro proveedor, o un modelo en tu equipo con Ollama (sin clave):
HUELLA_IA_URL=http://localhost:11434/v1 HUELLA_IA_MODELO=qwen2.5 huella analizar proyecto.docx --parafrasis
```

En la aplicación la clave se guarda en el llavero del sistema (Secret Service en Linux, Llavero
en macOS, Administrador de credenciales en Windows), nunca en un archivo.

### Asistente IA

El asistente lee un análisis guardado y responde dos cosas:

- **Explicación por secciones:** dónde está el peso del índice (cuántos puntos aporta cada
  sección, no solo su porcentaje), por qué suele pasar en esa clase de sección y por dónde
  empezar a revisar.
- **Orientación por fragmento:** qué clase de coincidencia es (frase técnica, definición,
  cita, dato o párrafo parecido), por qué coincide, qué hacer y una idea corta para empezar.

No reescribe el texto ni da frases para pegar, y no propone cambiar palabras por sinónimos para
bajar el número: orienta hacia citar bien y redactar con voz propia. Huella además lo controla
en código: si una idea copia el texto o la fuente se descarta, y si es larga se corta. Las
instrucciones están en `crates/huella-ia/prompts/`.

Se envían la tabla de secciones y hasta 30 fragmentos que coinciden, cada uno con el texto de
su fuente (en un proyecto típico, unas 2 000 palabras); nunca el documento completo. Usa la misma
configuración que la paráfrasis:

```sh
huella analizar proyecto.docx --guardar analisis.huella
huella asistente analisis.huella --simular            # solo muestra qué se enviaría
huella asistente analisis.huella --html reporte.html  # consulta y guarda la respuesta
```

La respuesta queda guardada en el `.huella` y aparece en la pantalla *Asistente IA* de la
aplicación y en la pestaña *Asistente* del reporte HTML.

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
| `huella-ia` | Paráfrasis y asistente con un modelo de lenguaje por API |
| `huella-reporte` | Reportes HTML/PDF y archivos `.huella` |
| `huella-cli` | Línea de comandos (`huella`) |
| `huella-gui` | Aplicación de escritorio |

## Licencia

Disponible bajo [MIT](LICENSE-MIT) o [Apache 2.0](LICENSE-APACHE), a tu elección.

La aplicación incluye la tipografía [Inter](https://rsms.me/inter/), bajo la
[SIL Open Font License 1.1](assets/fuentes/OFL-Inter.txt).
