//! Reporte en PDF: portada con el índice, mapa por secciones, lista de fuentes y el texto
//! con cada coincidencia resaltada en el color de su fuente.
//!
//! Usa las fuentes estándar Helvetica y Helvetica-Bold, que todo lector de PDF trae, así que
//! no incrusta tipografías. Los caracteres fuera de `WinAnsi` (el alfabeto latino, comillas
//! tipográficas, guiones y puntos suspensivos) se cambian por `?`.

use std::fmt::Write as _;

use huella_texto::Clase;

use crate::Proyecto;
use crate::metricas::{HELVETICA, HELVETICA_NEGRITA};
use crate::vista::{Pieza, Vista, cuenta, describir_exclusiones, fecha};

const ANCHO: f64 = 595.28;
const ALTO: f64 = 841.89;
const MARGEN_X: f64 = 56.0;
const MARGEN_ARRIBA: f64 = 64.0;
const MARGEN_ABAJO: f64 = 60.0;
const TEXTO: Color = Color(0.106, 0.125, 0.2);
const SUAVE: Color = Color(0.4, 0.44, 0.52);
const INDIGO: Color = Color(0.31, 0.275, 0.898);
const LINEA: Color = Color(0.894, 0.906, 0.933);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Color(f64, f64, f64);

impl Color {
    fn hex(hex: &str) -> Self {
        let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
        let c = |d: u32| f64::from((v >> d) & 0xFF) / 255.0;
        Color(c(16), c(8), c(0))
    }

    fn relleno(self) -> String {
        format!("{:.3} {:.3} {:.3} rg", self.0, self.1, self.2)
    }
}

/// Carácter en `WinAnsiEncoding`.
fn win_ansi(c: char) -> u8 {
    let cp = u32::from(c);
    match c {
        ' '..='~' | '\u{A0}'..='\u{FF}' => u8::try_from(cp).unwrap_or(b'?'),
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        '\t' | '\n' | '\r' => b' ',
        _ => b'?',
    }
}

fn ancho(texto: &str, negrita: bool, tam: f64) -> f64 {
    let tabla = if negrita {
        &HELVETICA_NEGRITA
    } else {
        &HELVETICA
    };
    let milesimas: u32 = texto
        .chars()
        .map(|c| u32::from(tabla[usize::from(win_ansi(c))]))
        .sum();
    f64::from(milesimas) * tam / 1000.0
}

/// Cadena literal de PDF en `WinAnsi`, con `(`, `)` y `\` escapados.
fn cadena(texto: &str) -> Vec<u8> {
    let mut v = Vec::with_capacity(texto.len() + 2);
    v.push(b'(');
    for c in texto.chars() {
        let b = win_ansi(c);
        if matches!(b, b'(' | b')' | b'\\') {
            v.push(b'\\');
        }
        v.push(b);
    }
    v.push(b')');
    v
}

/// Una palabra con su estilo, lista para acomodar en una línea.
#[derive(Debug, Clone)]
struct Palabra {
    texto: String,
    negrita: bool,
    color: Color,
    /// Fondo y número de fuente de la coincidencia.
    marca: Option<(Color, Color, usize)>,
    /// Es la primera palabra de una coincidencia: lleva el número delante.
    insignia: bool,
}

/// Contenido de una página: operadores de PDF, en bytes.
#[derive(Default)]
struct Pagina {
    contenido: Vec<u8>,
}

impl Pagina {
    fn op(&mut self, op: &str) {
        self.contenido.extend_from_slice(op.as_bytes());
        self.contenido.push(b'\n');
    }

    fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, color: Color) {
        self.op(&format!(
            "{} {x:.2} {y:.2} {w:.2} {h:.2} re f",
            color.relleno()
        ));
    }

    fn texto(&mut self, x: f64, y: f64, texto: &str, negrita: bool, tam: f64, color: Color) {
        let fuente = if negrita { "F2" } else { "F1" };
        self.op(&format!(
            "BT /{fuente} {tam:.1} Tf {} {x:.2} {y:.2} Td",
            color.relleno()
        ));
        self.contenido.extend_from_slice(&cadena(texto));
        self.op(" Tj ET");
    }
}

struct Lienzo {
    paginas: Vec<Pagina>,
    y: f64,
    encabezado: String,
}

impl Lienzo {
    fn new(encabezado: String) -> Self {
        let mut l = Self {
            paginas: Vec::new(),
            y: 0.0,
            encabezado,
        };
        l.nueva_pagina();
        l
    }

    fn pagina(&mut self) -> &mut Pagina {
        self.paginas.last_mut().expect("siempre hay una página")
    }

    fn nueva_pagina(&mut self) {
        let mut p = Pagina::default();
        p.texto(MARGEN_X, ALTO - 36.0, &self.encabezado, false, 8.0, SUAVE);
        p.rect(MARGEN_X, ALTO - 42.0, ANCHO - 2.0 * MARGEN_X, 0.6, LINEA);
        self.paginas.push(p);
        self.y = ALTO - MARGEN_ARRIBA;
    }

    /// Pasa a otra página si no queda `alto` de espacio.
    fn asegurar(&mut self, alto: f64) {
        if self.y - alto < MARGEN_ABAJO {
            self.nueva_pagina();
        }
    }

    fn espacio(&mut self, alto: f64) {
        self.y -= alto;
    }

    /// Una línea de texto simple.
    fn linea(&mut self, texto: &str, negrita: bool, tam: f64, color: Color) {
        self.asegurar(tam * 1.4);
        self.y -= tam * 1.4;
        let y = self.y;
        self.pagina().texto(MARGEN_X, y, texto, negrita, tam, color);
    }

    /// Un párrafo con ajuste de línea.
    fn parrafo(&mut self, palabras: &[Palabra], tam: f64, sangria: f64) {
        let ancho_linea = ANCHO - 2.0 * MARGEN_X - sangria;
        let alto_linea = tam * 1.5;
        let espacio = ancho(" ", false, tam);
        let insignia = |n: usize| ancho(&n.to_string(), true, tam * 0.6) + 4.0;
        let medir = |p: &Palabra| {
            ancho(&p.texto, p.negrita, tam)
                + if p.insignia {
                    p.marca.map_or(0.0, |(_, _, n)| insignia(n) + 2.0)
                } else {
                    0.0
                }
        };

        let mut lineas: Vec<Vec<&Palabra>> = vec![Vec::new()];
        let mut x = 0.0;
        for p in palabras {
            let w = medir(p);
            let actual = lineas.last_mut().expect("hay una línea");
            if !actual.is_empty() && x + espacio + w > ancho_linea {
                lineas.push(vec![p]);
                x = w;
            } else {
                if !actual.is_empty() {
                    x += espacio;
                }
                actual.push(p);
                x += w;
            }
        }

        for linea in lineas.iter().filter(|l| !l.is_empty()) {
            self.asegurar(alto_linea);
            self.y -= alto_linea;
            let base = self.y + tam * 0.3;
            let pagina = self.pagina();
            let mut x = MARGEN_X + sangria;
            for (i, p) in linea.iter().enumerate() {
                let w = medir(p);
                let sigue_marcada = linea
                    .get(i + 1)
                    .is_some_and(|s| s.marca.map(|m| m.2) == p.marca.map(|m| m.2) && !s.insignia);
                if let Some((_, claro, _)) = p.marca {
                    let extra = if sigue_marcada { espacio } else { 0.0 };
                    pagina.rect(
                        x - 1.0,
                        base - tam * 0.28,
                        w + extra + 2.0,
                        tam * 1.22,
                        claro,
                    );
                }
                let mut xt = x;
                if p.insignia {
                    if let Some((fuerte, _, n)) = p.marca {
                        let wi = insignia(n);
                        pagina.rect(x, base - 0.5, wi, tam * 0.78, fuerte);
                        pagina.texto(
                            x + 2.0,
                            base + 1.2,
                            &n.to_string(),
                            true,
                            tam * 0.6,
                            Color(1.0, 1.0, 1.0),
                        );
                        xt += wi + 2.0;
                    }
                }
                pagina.texto(xt, base, &p.texto, p.negrita, tam, p.color);
                x += w + espacio;
            }
        }
    }

    /// Agrega pie de página y arma el archivo.
    fn terminar(mut self) -> Vec<u8> {
        let total = self.paginas.len();
        for (i, p) in self.paginas.iter_mut().enumerate() {
            let pie = format!("Página {} de {total}", i + 1);
            let w = ancho(&pie, false, 8.0);
            p.texto(ANCHO - MARGEN_X - w, 32.0, &pie, false, 8.0, SUAVE);
            p.texto(
                MARGEN_X,
                32.0,
                "Huella · el índice es una estimación",
                false,
                8.0,
                SUAVE,
            );
        }
        escribir_pdf(&self.paginas)
    }
}

fn comprimir(datos: &[u8]) -> Vec<u8> {
    use std::io::Write as _;
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    // Escribir en un Vec en memoria no falla.
    let _ = z.write_all(datos);
    z.finish().unwrap_or_default()
}

fn escribir_pdf(paginas: &[Pagina]) -> Vec<u8> {
    // Objetos: 1 catálogo, 2 páginas, 3 y 4 fuentes, luego (página, contenido) por página.
    let mut objetos: Vec<Vec<u8>> = Vec::new();
    let n = paginas.len();
    let kids = (0..n).fold(String::new(), |mut k, i| {
        let _ = write!(k, "{} 0 R ", 5 + 2 * i);
        k
    });
    objetos.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objetos.push(format!("<< /Type /Pages /Kids [{kids}] /Count {n} >>").into_bytes());
    for base in ["Helvetica", "Helvetica-Bold"] {
        objetos.push(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>"
            )
            .into_bytes(),
        );
    }
    for (i, p) in paginas.iter().enumerate() {
        objetos.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {ANCHO} {ALTO}] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                6 + 2 * i
            )
            .into_bytes(),
        );
        let comprimido = comprimir(&p.contenido);
        let mut stream = format!(
            "<< /Length {} /Filter /FlateDecode >>\nstream\n",
            comprimido.len()
        )
        .into_bytes();
        stream.extend_from_slice(&comprimido);
        stream.extend_from_slice(b"\nendstream");
        objetos.push(stream);
    }

    let mut salida: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut posiciones = Vec::with_capacity(objetos.len());
    for (i, obj) in objetos.iter().enumerate() {
        posiciones.push(salida.len());
        salida.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        salida.extend_from_slice(obj);
        salida.extend_from_slice(b"\nendobj\n");
    }
    let xref = salida.len();
    let mut tabla = format!("xref\n0 {}\n0000000000 65535 f \n", objetos.len() + 1);
    for p in posiciones {
        let _ = writeln!(tabla, "{p:010} 00000 n ");
    }
    let _ = write!(
        tabla,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objetos.len() + 1
    );
    salida.extend_from_slice(tabla.as_bytes());
    salida
}

fn palabras_simples(texto: &str, negrita: bool, color: Color) -> Vec<Palabra> {
    texto
        .split_whitespace()
        .map(|t| Palabra {
            texto: t.to_owned(),
            negrita,
            color,
            marca: None,
            insignia: false,
        })
        .collect()
}

/// Genera el reporte en PDF.
pub fn generar(proyecto: &Proyecto) -> Vec<u8> {
    let v = Vista::new(proyecto);
    let m = &proyecto.manifest;
    let mut l = Lienzo::new(format!("Huella · Reporte de similitud · {}", m.archivo));
    portada(&mut l, &v);
    l.nueva_pagina();
    l.linea("Documento", true, 16.0, TEXTO);
    l.espacio(6.0);
    texto(&mut l, &v);
    l.terminar()
}

#[allow(clippy::many_single_char_names, clippy::too_many_lines)]
fn portada(l: &mut Lienzo, v: &Vista) {
    let r = &v.resultado;
    let m = &v.proyecto.manifest;
    l.linea("Reporte de similitud", true, 22.0, TEXTO);
    l.espacio(4.0);
    l.parrafo(&palabras_simples(&m.archivo, false, SUAVE), 11.0, 0.0);
    l.linea(
        &format!(
            "Analizado el {} · {} palabras · {}",
            fecha(m.creado),
            v.resultado.palabras_totales,
            cuenta(v.proyecto.documento.paginas as usize, "página", "páginas")
        ),
        false,
        10.0,
        SUAVE,
    );
    l.espacio(20.0);
    l.linea("ÍNDICE DE SIMILITUD", true, 9.0, SUAVE);
    l.espacio(8.0);
    l.linea(&format!("{:.0} %", r.porcentaje()), true, 48.0, INDIGO);
    l.espacio(4.0);
    l.linea(
        &format!(
            "{} de {} palabras coinciden con {}",
            r.palabras_coincidentes,
            r.palabras_totales,
            cuenta(r.fuentes.len(), "fuente", "fuentes")
        ),
        false,
        10.0,
        SUAVE,
    );
    // Barra por fuente.
    l.espacio(12.0);
    let y = l.y;
    let ancho_barra = ANCHO - 2.0 * MARGEN_X;
    l.pagina().rect(
        MARGEN_X,
        y - 8.0,
        ancho_barra,
        8.0,
        Color(0.933, 0.941, 0.953),
    );
    let mut x = MARGEN_X;
    for f in &r.fuentes {
        let w = ancho_barra * f.porcentaje / 100.0;
        let color = Color::hex(Vista::color(v.numero(f.fuente)).0);
        l.pagina().rect(x, y - 8.0, w, 8.0, color);
        x += w;
    }
    l.espacio(20.0);
    for (tipo, pct) in v.por_tipo() {
        l.linea(
            &format!("{}: {pct:.0} %", tipo.nombre()),
            false,
            10.0,
            TEXTO,
        );
    }
    let exclusiones = describir_exclusiones(&v.proyecto.exclusiones);
    let excluido = if exclusiones.is_empty() {
        "nada".to_owned()
    } else {
        exclusiones.join(", ")
    };
    l.espacio(4.0);
    let mut texto = palabras_simples("Excluido:", true, TEXTO);
    texto.extend(palabras_simples(&excluido, false, TEXTO));
    l.parrafo(&texto, 10.0, 0.0);
    for a in &v.proyecto.documento.avisos {
        l.parrafo(
            &palabras_simples(
                &format!("Aviso: {}", a.mensaje()),
                false,
                Color(0.71, 0.33, 0.04),
            ),
            9.5,
            0.0,
        );
    }

    l.espacio(18.0);
    l.linea("Fuentes primarias", true, 13.0, TEXTO);
    l.espacio(4.0);
    if r.fuentes.is_empty() {
        l.linea("No hay coincidencias.", false, 10.0, SUAVE);
    }
    for f in &r.fuentes {
        let n = v.numero(f.fuente);
        let (fuerte, claro) = Vista::color(n);
        let mut fila = vec![Palabra {
            texto: format!("{:.1} %", f.porcentaje),
            negrita: true,
            color: Color::hex(fuerte),
            marca: Some((Color::hex(fuerte), Color::hex(claro), n)),
            insignia: true,
        }];
        fila.extend(palabras_simples(v.titulo_fuente(f.fuente), false, TEXTO));
        if let Some(fuente) = v.proyecto.fuente(f.fuente) {
            fila.extend(palabras_simples(
                &format!("· {}", fuente.meta.origen),
                false,
                SUAVE,
            ));
        }
        l.parrafo(&fila, 10.0, 0.0);
    }

    l.espacio(18.0);
    l.linea("Coincidencias por sección", true, 13.0, TEXTO);
    l.espacio(4.0);
    for s in v.secciones() {
        let fila = palabras_simples(
            &format!(
                "{:>3.0} %  ·  {} (p. {})",
                s.porcentaje(),
                s.titulo,
                s.pagina
            ),
            false,
            TEXTO,
        );
        l.parrafo(&fila, 9.5, 0.0);
    }
}

fn texto(l: &mut Lienzo, v: &Vista) {
    let mut pagina = 0;
    for (i, b) in v.proyecto.documento.bloques.iter().enumerate() {
        if b.pagina != pagina {
            pagina = b.pagina;
            l.espacio(4.0);
            l.linea(&format!("p. {pagina}"), true, 7.5, SUAVE);
        }
        let excluido = v.bloque_excluido(b.region);
        let (tam, negrita, sangria) = match b.clase {
            Clase::Titulo { nivel: 1 } => (13.0, true, 0.0),
            Clase::Titulo { .. } => (11.5, true, 0.0),
            Clase::CitaEnBloque => (10.0, false, 24.0),
            Clase::ElementoDeLista => (10.0, false, 12.0),
            Clase::NotaAlPie => (8.5, false, 0.0),
            Clase::CeldaDeTabla | Clase::Parrafo => (10.0, false, 0.0),
        };
        let color = if excluido { SUAVE } else { TEXTO };
        let mut palabras: Vec<Palabra> = Vec::new();
        for pieza in v.piezas(i) {
            match pieza {
                Pieza::Texto(t) => {
                    let mut nuevas = palabras_simples(t, negrita, color).into_iter();
                    // Puntuación pegada a la coincidencia anterior, como en "(2020).".
                    if !t.starts_with(char::is_whitespace) && !palabras.is_empty() {
                        if let Some(primera) = nuevas.next() {
                            if let Some(ultima) = palabras.last_mut() {
                                ultima.texto.push_str(&primera.texto);
                            }
                        }
                    }
                    palabras.extend(nuevas);
                }
                Pieza::Marca { texto, numero, .. } => {
                    let (fuerte, claro) = Vista::color(numero);
                    let marca = Some((Color::hex(fuerte), Color::hex(claro), numero));
                    for (j, t) in texto.split_whitespace().enumerate() {
                        palabras.push(Palabra {
                            texto: t.to_owned(),
                            negrita,
                            color,
                            marca,
                            insignia: j == 0,
                        });
                    }
                }
            }
        }
        if matches!(b.clase, Clase::Titulo { .. }) {
            l.espacio(6.0);
            l.asegurar(tam * 4.0);
        }
        l.parrafo(&palabras, tam, sangria);
        l.espacio(tam * 0.5);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codifica_en_win_ansi() {
        assert_eq!(
            cadena("Niño (“sí”)"),
            b"(Ni\xF1o \\(\x93s\xED\x94\\))".to_vec()
        );
        assert_eq!(win_ansi('Ω'), b'?');
    }

    #[test]
    fn mide_con_helvetica() {
        // "a" mide 556 milésimas de em en Helvetica.
        assert!((ancho("a", false, 10.0) - 5.56).abs() < 1e-9);
        assert!(ancho("Hola", true, 10.0) > ancho("Hola", false, 10.0));
    }

    #[test]
    fn pdf_valido_con_varias_paginas() {
        let mut l = Lienzo::new("prueba".to_owned());
        for _ in 0..200 {
            l.linea("Una línea de texto", false, 12.0, TEXTO);
        }
        let pdf = l.terminar();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        let texto = String::from_utf8_lossy(&pdf);
        assert!(texto.contains("/Count 5"));
    }
}
