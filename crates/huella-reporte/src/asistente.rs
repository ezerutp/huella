//! Resultado del asistente IA, tal como se guarda en el proyecto.

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// Lo que dijo el asistente sobre un análisis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asistente {
    /// Modelo que respondió.
    pub modelo: String,
    /// Segundos desde 1970 (UTC).
    pub creado: u64,
    pub explicacion: Explicacion,
    /// Una por fragmento consultado, en el orden del documento.
    pub sugerencias: Vec<Sugerencia>,
}

/// Explicación del reporte por secciones.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Explicacion {
    /// Dos o tres oraciones sobre el reporte completo.
    pub resumen: String,
    pub secciones: Vec<SeccionExplicada>,
    /// Por dónde empezar a revisar, en orden.
    pub prioridades: Vec<String>,
}

/// Cuánto pesa una sección en el índice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Peso {
    Alto,
    Medio,
    Bajo,
}

impl Peso {
    pub fn nombre(self) -> &'static str {
        match self {
            Self::Alto => "Peso alto",
            Self::Medio => "Peso medio",
            Self::Bajo => "Peso bajo",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeccionExplicada {
    pub titulo: String,
    pub peso: Peso,
    pub comentario: String,
}

/// Qué clase de coincidencia es un fragmento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TipoCoincidencia {
    /// Terminología o frase hecha del área.
    FraseTecnica,
    /// Definición de manual o de diccionario.
    Definicion,
    /// Cita textual (con o sin comillas).
    Cita,
    /// Dato estadístico o normativo.
    Dato,
    /// Párrafo o tramo largo parecido al de la fuente.
    Parrafo,
    Otro,
}

impl TipoCoincidencia {
    pub fn nombre(self) -> &'static str {
        match self {
            Self::FraseTecnica => "Frase técnica",
            Self::Definicion => "Definición",
            Self::Cita => "Cita",
            Self::Dato => "Dato",
            Self::Parrafo => "Párrafo parecido",
            Self::Otro => "Otro",
        }
    }
}

/// Orientación para un fragmento que coincide. No es un texto para copiar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sugerencia {
    /// Palabras del documento que cubre el fragmento.
    pub documento: Range<usize>,
    pub seccion: String,
    pub pagina: u32,
    /// Texto del documento.
    pub texto: String,
    /// Título de la fuente.
    pub fuente: String,
    pub tipo: TipoCoincidencia,
    /// Por qué coincide.
    pub por_que: String,
    /// Qué cambiar.
    pub que_cambiar: String,
    /// Una idea para empezar a redactar (corta, a propósito).
    pub idea: String,
}
