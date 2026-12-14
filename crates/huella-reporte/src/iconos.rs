//! Íconos de `assets/iconos`, con el color del texto que los rodea.

macro_rules! icono {
    ($nombre:ident, $archivo:literal) => {
        pub(crate) fn $nombre() -> String {
            include_str!(concat!("../../../assets/iconos/", $archivo, ".svg"))
                .replace("#1B2033", "currentColor")
                .replace("<svg ", "<svg class=\"icono\" aria-hidden=\"true\" ")
        }
    };
}

icono!(alerta, "alerta");
icono!(documento, "documento");
icono!(externo, "externo");
icono!(imprimir, "pdf");
icono!(reporte, "reporte");
