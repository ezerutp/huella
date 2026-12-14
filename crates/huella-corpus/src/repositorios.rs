//! Repositorios conocidos y cómo pedirles una página de metadatos.

use huella_motor::TipoFuente;
use url::Url;

use crate::fuentes::{self, CAMPOS_VUFIND, Pagina};
use crate::red::Red;
use crate::{Error, Result};

/// Cómo se cosecha un repositorio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origen {
    /// OAI-PMH con `oai_dc` (DSpace y casi todos los repositorios institucionales).
    Oai { url: &'static str },
    /// API REST de VuFind (`/api/v1/search`), con una búsqueda por cada tema de educación.
    VuFind {
        url: &'static str,
        filtros: &'static [&'static str],
    },
    /// OpenAlex: artículos de acceso abierto, con un filtro de la API.
    OpenAlex { filtro: &'static str },
    /// CORE: necesita una clave gratuita (`CORE_API_KEY`).
    Core { consulta: &'static str },
}

/// Un repositorio del catálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repositorio {
    /// Nombre corto para la línea de comandos (`alicia`, `ucv`…).
    pub clave: &'static str,
    pub nombre: &'static str,
    pub origen: Origen,
    pub tipo: TipoFuente,
}

/// Búsquedas de educación en VuFind. Se piden todas: los repetidos se descartan solos.
const TEMAS: &[&str] = &[
    "comprensión lectora",
    "producción de textos",
    "lectura",
    "escritura",
    "competencias comunicativas",
    "educación primaria",
    "educación inicial",
    "estrategias didácticas",
    "aprendizaje",
    "desempeño docente",
    "práctica pedagógica",
    "rendimiento académico",
    "convivencia escolar",
    "matemática",
    "educación",
];

/// Repositorios que se cosechan por defecto, en este orden.
pub fn catalogo() -> Vec<Repositorio> {
    let oai = |clave, nombre, url| Repositorio {
        clave,
        nombre,
        origen: Origen::Oai { url },
        tipo: TipoFuente::Repositorio,
    };
    vec![
        Repositorio {
            clave: "alicia",
            nombre: "ALICIA – CONCYTEC",
            origen: Origen::VuFind {
                url: "https://alicia.concytec.gob.pe/vufind/api/v1/search",
                filtros: &[],
            },
            tipo: TipoFuente::Repositorio,
        },
        oai(
            "ucv",
            "Universidad César Vallejo",
            "https://repositorio.ucv.edu.pe/oai/request",
        ),
        oai(
            "uladech",
            "Universidad Católica Los Ángeles de Chimbote",
            "https://repositorio.uladech.edu.pe/oai/request",
        ),
        oai(
            "unap",
            "Universidad Nacional del Altiplano",
            "https://repositorio.unap.edu.pe/server/oai/request",
        ),
        oai(
            "upeu",
            "Universidad Peruana Unión",
            "https://repositorio.upeu.edu.pe/server/oai/request",
        ),
        oai(
            "untumbes",
            "Universidad Nacional de Tumbes",
            "https://repositorio.untumbes.edu.pe/server/oai/request",
        ),
        oai(
            "unsa",
            "Universidad Nacional de San Agustín",
            "https://repositorio.unsa.edu.pe/oai/request",
        ),
        oai(
            "unsaac",
            "Universidad Nacional San Antonio Abad del Cusco",
            "https://repositorio.unsaac.edu.pe/oai/request",
        ),
        oai(
            "upch",
            "Universidad Peruana Cayetano Heredia",
            "https://repositorio.upch.edu.pe/oai/request",
        ),
        oai(
            "uncp",
            "Universidad Nacional del Centro del Perú",
            "https://repositorio.uncp.edu.pe/server/oai/request",
        ),
        Repositorio {
            clave: "lareferencia",
            nombre: "La Referencia",
            origen: Origen::VuFind {
                url: "https://buscador.lareferencia.info/api/v1/search",
                filtros: &["language:\"spa\""],
            },
            tipo: TipoFuente::Repositorio,
        },
        Repositorio {
            clave: "openalex",
            nombre: "OpenAlex",
            origen: Origen::OpenAlex {
                filtro: "language:es,open_access.is_oa:true,primary_topic.subfield.id:3304",
            },
            tipo: TipoFuente::Publicacion,
        },
        Repositorio {
            clave: "core",
            nombre: "CORE",
            origen: Origen::Core {
                consulta: "(comprensión lectora OR educación primaria OR didáctica) AND language.code:es",
            },
            tipo: TipoFuente::Publicacion,
        },
    ]
}

/// Claves de API opcionales.
#[derive(Debug, Clone, Default)]
pub(crate) struct Claves {
    pub openalex: Option<String>,
    pub core: Option<String>,
}

fn url(base: &str, parametros: &[(&str, &str)]) -> Result<Url> {
    Url::parse_with_params(base, parametros).map_err(|e| Error::Formato {
        origen: base.to_owned(),
        detalle: e.to_string(),
    })
}

/// Pide la página siguiente a `cursor` (`None`: la primera).
#[allow(clippy::too_many_lines)]
pub(crate) async fn pagina(
    red: &Red,
    repo: &Repositorio,
    cursor: Option<&str>,
    claves: &Claves,
) -> Result<Pagina> {
    match &repo.origen {
        Origen::Oai { url: base } => {
            let u = match cursor {
                None => url(
                    base,
                    &[("verb", "ListRecords"), ("metadataPrefix", "oai_dc")],
                )?,
                Some(token) => url(base, &[("verb", "ListRecords"), ("resumptionToken", token)])?,
            };
            let r = red.obtener(&u, 200).await?;
            fuentes::oai(&r.texto())
        }
        Origen::VuFind { url: base, filtros } => {
            let (tema, pagina) = cursor_vufind(cursor);
            let Some(consulta) = TEMAS.get(tema) else {
                return Ok(Pagina::default());
            };
            let pagina_txt = pagina.to_string();
            let mut parametros = vec![
                ("lookfor", *consulta),
                ("type", "AllFields"),
                ("limit", "100"),
                ("page", pagina_txt.as_str()),
            ];
            for campo in CAMPOS_VUFIND {
                parametros.push(("field[]", campo));
            }
            for filtro in *filtros {
                parametros.push(("filter[]", filtro));
            }
            let u = url(base, &parametros)?;
            let r = red.obtener(&u, 50).await?;
            let (registros, total) = fuentes::vufind(&r.texto())?;
            let hay_mas = !registros.is_empty() && u64::from(pagina) * 100 < total;
            let siguiente = if hay_mas {
                format!("{tema}:{}", pagina + 1)
            } else {
                format!("{}:1", tema + 1)
            };
            Ok(Pagina {
                registros,
                siguiente: (hay_mas || tema + 1 < TEMAS.len()).then_some(siguiente),
                total: None,
            })
        }
        Origen::OpenAlex { filtro } => {
            // Sin clave, OpenAlex no permite paginar con cursor: se pide por número de página
            // (hasta 10 000 resultados). El cursor guardado es `p:N` o el cursor de la API.
            let campos =
                "id,display_name,publication_year,authorships,best_oa_location,doi,type,language";
            let mut parametros = vec![("filter", *filtro), ("per-page", "100"), ("select", campos)];
            let por_paginas =
                claves.openalex.is_none() || cursor.is_some_and(|c| c.starts_with("p:"));
            let numero: u32 = cursor
                .and_then(|c| c.strip_prefix("p:"))
                .and_then(|n| n.parse().ok())
                .unwrap_or(1);
            let pagina_txt = numero.to_string();
            if por_paginas {
                parametros.push(("page", &pagina_txt));
            } else {
                parametros.push(("cursor", cursor.unwrap_or("*")));
            }
            if let Some(k) = &claves.openalex {
                parametros.push(("api_key", k.as_str()));
            }
            let u = url("https://api.openalex.org/works", &parametros)?;
            let r = red.obtener(&u, 50).await?;
            let mut p = fuentes::openalex(&r.texto())?;
            if por_paginas {
                p.siguiente =
                    (!p.registros.is_empty() && numero < 100).then(|| format!("p:{}", numero + 1));
            }
            Ok(p)
        }
        Origen::Core { consulta } => {
            let Some(clave) = &claves.core else {
                return Err(Error::Formato {
                    origen: "CORE".into(),
                    detalle: "falta la clave (variable CORE_API_KEY)".into(),
                });
            };
            let desde: u64 = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
            let desde_txt = desde.to_string();
            let u = url(
                "https://api.core.ac.uk/v3/search/works",
                &[("q", consulta), ("limit", "100"), ("offset", &desde_txt)],
            )?;
            let autorizacion = format!("Bearer {clave}");
            let r = red
                .obtener_con(&u, 50, &[("Authorization", &autorizacion)])
                .await?;
            let (registros, total) = fuentes::core(&r.texto())?;
            let siguiente = desde + registros.len() as u64;
            Ok(Pagina {
                siguiente: (!registros.is_empty() && siguiente < total)
                    .then(|| siguiente.to_string()),
                registros,
                total: Some(total),
            })
        }
    }
}

fn cursor_vufind(cursor: Option<&str>) -> (usize, u32) {
    cursor
        .and_then(|c| c.split_once(':'))
        .and_then(|(t, p)| Some((t.parse().ok()?, p.parse().ok()?)))
        .unwrap_or((0, 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claves_unicas() {
        let c = catalogo();
        for (i, r) in c.iter().enumerate() {
            assert!(c[i + 1..].iter().all(|o| o.clave != r.clave), "{}", r.clave);
        }
    }

    #[test]
    fn cursores_de_vufind() {
        assert_eq!(cursor_vufind(None), (0, 1));
        assert_eq!(cursor_vufind(Some("3:12")), (3, 12));
        assert_eq!(cursor_vufind(Some("roto")), (0, 1));
    }
}
