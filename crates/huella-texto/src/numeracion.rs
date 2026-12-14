//! Numeración automática de listas y títulos del DOCX (`word/numbering.xml`).

use std::collections::HashMap;

use quick_xml::NsReader;
use quick_xml::events::{BytesStart, Event};

use crate::Result;

#[derive(Debug, Clone, Default)]
struct Nivel {
    formato: String,
    plantilla: String,
    inicio: u32,
    legal: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Numeraciones {
    /// `abstractNumId` → niveles.
    abstractas: HashMap<String, Vec<Nivel>>,
    /// `numId` → (`abstractNumId`, inicios sobrescritos por nivel).
    numeros: HashMap<String, (String, HashMap<usize, u32>)>,
    /// Contadores por `numId`.
    contadores: HashMap<String, Vec<Option<u32>>>,
}

impl Numeraciones {
    #[allow(clippy::too_many_lines)]
    pub fn leer(xml: &str) -> Result<Self> {
        let mut lector = NsReader::from_str(xml);
        let mut n = Self::default();
        let mut abstracta: Option<(String, Vec<Nivel>)> = None;
        let mut nivel: Option<(usize, Nivel)> = None;
        let mut numero: Option<(String, String, HashMap<usize, u32>)> = None;
        let mut nivel_sobrescrito: Option<usize> = None;
        loop {
            let (_, evento) = lector.read_resolved_event()?;
            match evento {
                Event::Start(ref e) | Event::Empty(ref e) => {
                    let attrs = super_attrs(e);
                    let v = |k: &str| attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
                    match e.local_name().as_ref() {
                        "abstractNum" => {
                            abstracta = v("abstractNumId").map(|id| (id, Vec::new()));
                        }
                        "lvl" if abstracta.is_some() => {
                            let ilvl = v("ilvl").and_then(|s| s.parse().ok()).unwrap_or(0);
                            nivel = Some((
                                ilvl,
                                Nivel {
                                    inicio: 1,
                                    ..Nivel::default()
                                },
                            ));
                        }
                        "start" => {
                            let inicio = v("val").and_then(|s| s.parse().ok()).unwrap_or(1);
                            if let Some((_, nv)) = nivel.as_mut() {
                                nv.inicio = inicio;
                            } else if let (Some((_, _, sob)), Some(i)) =
                                (numero.as_mut(), nivel_sobrescrito)
                            {
                                sob.insert(i, inicio);
                            }
                        }
                        "startOverride" => {
                            let inicio = v("val").and_then(|s| s.parse().ok()).unwrap_or(1);
                            if let (Some((_, _, sob)), Some(i)) =
                                (numero.as_mut(), nivel_sobrescrito)
                            {
                                sob.insert(i, inicio);
                            }
                        }
                        "numFmt" => {
                            if let Some((_, nv)) = nivel.as_mut() {
                                nv.formato = v("val").unwrap_or_default();
                            }
                        }
                        "lvlText" => {
                            if let Some((_, nv)) = nivel.as_mut() {
                                nv.plantilla = v("val").unwrap_or_default();
                            }
                        }
                        "isLgl" => {
                            if let Some((_, nv)) = nivel.as_mut() {
                                nv.legal = true;
                            }
                        }
                        "num" => {
                            numero = v("numId").map(|id| (id, String::new(), HashMap::new()));
                        }
                        "abstractNumId" => {
                            if let (Some((_, abs, _)), Some(val)) = (numero.as_mut(), v("val")) {
                                *abs = val;
                            }
                        }
                        "lvlOverride" => {
                            nivel_sobrescrito = v("ilvl").and_then(|s| s.parse().ok());
                        }
                        _ => {}
                    }
                }
                Event::End(ref e) => match e.local_name().as_ref() {
                    "lvl" => {
                        if let (Some((i, nv)), Some((_, niveles))) =
                            (nivel.take(), abstracta.as_mut())
                        {
                            if niveles.len() <= i {
                                niveles.resize(i + 1, Nivel::default());
                            }
                            niveles[i] = nv;
                        }
                    }
                    "abstractNum" => {
                        if let Some((id, niveles)) = abstracta.take() {
                            n.abstractas.insert(id, niveles);
                        }
                    }
                    "lvlOverride" => nivel_sobrescrito = None,
                    "num" => {
                        if let Some((id, abs, sob)) = numero.take() {
                            n.numeros.insert(id, (abs, sob));
                        }
                    }
                    _ => {}
                },
                Event::Eof => break,
                _ => {}
            }
        }
        Ok(n)
    }

    /// Etiqueta del siguiente párrafo con esta numeración, como `1.2.` o `b)`.
    /// Devuelve `None` para viñetas y numeraciones vacías.
    pub fn siguiente(&mut self, num_id: &str, ilvl: usize) -> Option<String> {
        let (abstracta, sobrescritos) = self.numeros.get(num_id)?;
        let niveles = self.abstractas.get(abstracta)?;
        let nivel = niveles.get(ilvl)?;
        let inicio = |i: usize| {
            sobrescritos
                .get(&i)
                .copied()
                .or_else(|| niveles.get(i).map(|n| n.inicio))
                .unwrap_or(1)
        };
        let contadores = self.contadores.entry(num_id.to_owned()).or_default();
        if contadores.len() <= ilvl {
            contadores.resize(ilvl + 1, None);
        }
        contadores[ilvl] = Some(contadores[ilvl].map_or(inicio(ilvl), |c| c + 1));
        for c in contadores.iter_mut().skip(ilvl + 1) {
            *c = None;
        }
        if nivel.formato == "bullet" || nivel.formato == "none" {
            return None;
        }
        let mut etiqueta = nivel.plantilla.clone();
        for (i, n) in niveles.iter().enumerate().take(ilvl + 1) {
            let marca = format!("%{}", i + 1);
            if !etiqueta.contains(&marca) {
                continue;
            }
            let valor = contadores
                .get(i)
                .copied()
                .flatten()
                .unwrap_or_else(|| inicio(i));
            let formato = if nivel.legal {
                "decimal"
            } else {
                n.formato.as_str()
            };
            etiqueta = etiqueta.replace(&marca, &formatear(valor, formato));
        }
        let etiqueta = etiqueta.trim().to_owned();
        (!etiqueta.is_empty()).then_some(etiqueta)
    }
}

fn super_attrs(e: &BytesStart) -> Vec<(String, String)> {
    e.attributes()
        .flatten()
        .map(|a| {
            let nombre = a.key.local_name().as_ref().to_owned();
            let valor = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(std::borrow::Cow::into_owned)
                .unwrap_or_default();
            (nombre, valor)
        })
        .collect()
}

fn formatear(n: u32, formato: &str) -> String {
    match formato {
        "lowerLetter" => letras(n).to_lowercase(),
        "upperLetter" => letras(n),
        "lowerRoman" => romano(n).to_lowercase(),
        "upperRoman" => romano(n),
        "decimalZero" => format!("{n:02}"),
        _ => n.to_string(),
    }
}

/// 1 → A, 26 → Z, 27 → AA (como Word: la letra se repite).
fn letras(n: u32) -> String {
    if n == 0 {
        return String::new();
    }
    let indice = (n - 1) % 26;
    let veces = (n - 1) / 26 + 1;
    let letra = char::from(b'A' + u8::try_from(indice).unwrap_or(0));
    std::iter::repeat_n(letra, veces as usize).collect()
}

fn romano(mut n: u32) -> String {
    const TABLA: &[(u32, &str)] = &[
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut s = String::new();
    for &(valor, simbolo) in TABLA {
        while n >= valor {
            s.push_str(simbolo);
            n -= valor;
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
      <w:abstractNum w:abstractNumId="0">
        <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="upperRoman"/><w:lvlText w:val="%1."/></w:lvl>
        <w:lvl w:ilvl="1"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1.%2."/><w:isLgl/></w:lvl>
      </w:abstractNum>
      <w:abstractNum w:abstractNumId="1">
        <w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="lowerLetter"/><w:lvlText w:val="%1)"/></w:lvl>
      </w:abstractNum>
      <w:abstractNum w:abstractNumId="2">
        <w:lvl w:ilvl="0"><w:numFmt w:val="bullet"/><w:lvlText w:val=""/></w:lvl>
      </w:abstractNum>
      <w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>
      <w:num w:numId="2"><w:abstractNumId w:val="1"/>
        <w:lvlOverride w:ilvl="0"><w:startOverride w:val="3"/></w:lvlOverride></w:num>
      <w:num w:numId="3"><w:abstractNumId w:val="2"/></w:num>
    </w:numbering>"#;

    #[test]
    fn numera_niveles_y_reinicia() {
        let mut n = Numeraciones::leer(XML).unwrap();
        assert_eq!(n.siguiente("1", 0).as_deref(), Some("I."));
        assert_eq!(n.siguiente("1", 1).as_deref(), Some("1.1."));
        assert_eq!(n.siguiente("1", 1).as_deref(), Some("1.2."));
        assert_eq!(n.siguiente("1", 0).as_deref(), Some("II."));
        assert_eq!(n.siguiente("1", 1).as_deref(), Some("2.1."));
        assert_eq!(n.siguiente("2", 0).as_deref(), Some("c)"));
        assert_eq!(n.siguiente("2", 0).as_deref(), Some("d)"));
        assert_eq!(n.siguiente("3", 0), None);
        assert_eq!(n.siguiente("99", 0), None);
    }

    #[test]
    fn formatos() {
        assert_eq!(formatear(4, "lowerRoman"), "iv");
        assert_eq!(formatear(28, "upperLetter"), "BB");
        assert_eq!(formatear(7, "decimalZero"), "07");
    }
}
