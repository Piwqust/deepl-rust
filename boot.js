/* Runs before first paint: flags for CSS so hidden-until-revealed states never flash. External file on purpose (CSP). */
(function (d) {
  var h = d.documentElement;
  h.classList.add('js');
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) h.classList.add('motion');
  if (matchMedia('(hover: none)').matches) h.classList.add('touch');
  setTimeout(function () {
    if (!h.dataset.ready) h.classList.remove('motion');
  }, 4000);
})(document);
