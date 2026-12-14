# Empaqueta los binarios ya compilados (herramientas/empaquetar.sh); no compila.
# Los binarios ya vienen sin símbolos: no hay paquete de depuración.
%global debug_package %{nil}
Name:           huella
Version:        %{version}
Release:        1
Summary:        Verificador de similitud académica libre y local
License:        MIT OR Apache-2.0
URL:            https://github.com/ezerutp/huella
BuildArch:      x86_64
Recommends:     poppler-utils
Recommends:     xdg-desktop-portal

%description
Huella ayuda a estudiantes a revisar su trabajo de investigación antes de
entregarlo: calcula un índice de similitud contra un corpus local de tesis de
acceso abierto, resalta las frases que coinciden y dice con qué fuente.
Incluye la aplicación de escritorio (huella-gui) y la línea de comandos (huella).

%install
install -Dm755 %{fuente}/huella %{buildroot}%{_bindir}/huella
install -Dm755 %{fuente}/huella-gui %{buildroot}%{_bindir}/huella-gui
install -Dm644 %{fuente}/huella.desktop %{buildroot}%{_datadir}/applications/huella.desktop
install -Dm644 %{fuente}/huella.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/huella.png
install -Dm644 %{fuente}/README.md %{buildroot}%{_docdir}/huella/README.md
install -Dm644 %{fuente}/LICENSE-MIT %{buildroot}%{_datadir}/licenses/huella/LICENSE-MIT
install -Dm644 %{fuente}/LICENSE-APACHE %{buildroot}%{_datadir}/licenses/huella/LICENSE-APACHE

%files
%{_bindir}/huella
%{_bindir}/huella-gui
%{_datadir}/applications/huella.desktop
%{_datadir}/icons/hicolor/256x256/apps/huella.png
%doc %{_docdir}/huella/README.md
%license %{_datadir}/licenses/huella/LICENSE-MIT
%license %{_datadir}/licenses/huella/LICENSE-APACHE

%changelog
* Mon Dec 14 2026 ezerutp <142553463+ezerutp@users.noreply.github.com> - 0.2.1-1
- El aviso de párrafos revisados ya no ocupa toda la pestaña Documento.

* Mon Dec 14 2026 ezerutp <142553463+ezerutp@users.noreply.github.com> - 0.2.0-1
- Reescribir párrafos desde el reporte, a mano o con una paráfrasis de la IA que
  conserva las citas; reanalizar y exportar una copia del DOCX revisado.
- Detección opcional de escritura con IA por párrafo, aparte del índice, con los
  párrafos marcados en amarillo.

* Mon Dec 14 2026 ezerutp <142553463+ezerutp@users.noreply.github.com> - 0.1.0-1
- Primera versión publicada.
