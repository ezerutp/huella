(function () {
  "use strict";
  var datos = JSON.parse(document.getElementById("datos").textContent);
  var $ = function (id) { return document.getElementById(id); };

  document.querySelectorAll(".pestanas button").forEach(function (boton) {
    boton.addEventListener("click", function () {
      document.querySelectorAll(".pestanas button").forEach(function (b) { b.classList.toggle("activa", b === boton); });
      document.querySelectorAll(".panel").forEach(function (p) { p.classList.toggle("activo", p.id === boton.dataset.panel); });
    });
  });

  var lado = $("lado");
  var seleccionada = null;
  function mostrar(marca) {
    var t = datos[Number(marca.dataset.t)];
    if (!t) { return; }
    if (seleccionada) { seleccionada.classList.remove("sel"); }
    seleccionada = marca;
    marca.classList.add("sel");
    lado.style.setProperty("--c", t.color);
    lado.style.setProperty("--l", t.claro);
    $("lado-num").textContent = t.numero;
    $("lado-titulo").textContent = t.titulo;
    $("lado-palabras").textContent = t.palabras + " palabras";
    $("lado-fuente").textContent = "Fuente " + t.numero;
    $("lado-fuente").title = t.origen;
    $("lado-doc").textContent = t.documento;
    $("lado-antes").textContent = t.antes ? "…" + t.antes : "";
    $("lado-texto").textContent = t.texto;
    $("lado-despues").textContent = t.despues ? t.despues + "…" : "";
    lado.classList.remove("oculto");
  }
  function cerrar() {
    lado.classList.add("oculto");
    if (seleccionada) { seleccionada.classList.remove("sel"); seleccionada = null; }
  }
  $("documento").addEventListener("click", function (e) {
    var marca = e.target.closest("mark.m");
    if (marca) { mostrar(marca); }
  });
  $("documento").addEventListener("keydown", function (e) {
    if (e.key === "Enter" && e.target.matches("mark.m")) { mostrar(e.target); }
  });
  $("lado-cerrar").addEventListener("click", cerrar);
  document.addEventListener("keydown", function (e) { if (e.key === "Escape") { cerrar(); } });

  var filtro = null;
  function filtrar(item) {
    var n = item.dataset.n;
    filtro = filtro === n ? null : n;
    document.querySelectorAll(".fuentes li").forEach(function (li) { li.classList.toggle("activa", li.dataset.n === filtro); });
    var primera = null;
    document.querySelectorAll("mark.m").forEach(function (m) {
      var apagada = filtro !== null && m.dataset.n !== filtro;
      m.classList.toggle("apagada", apagada);
      if (!apagada && filtro !== null && !primera) { primera = m; }
    });
    if (primera) { primera.scrollIntoView({ behavior: "smooth", block: "center" }); }
  }
  document.querySelectorAll(".fuentes li").forEach(function (li) {
    li.addEventListener("click", function (e) { if (!e.target.closest("a")) { filtrar(li); } });
    li.addEventListener("keydown", function (e) { if (e.key === "Enter") { filtrar(li); } });
  });
})();
