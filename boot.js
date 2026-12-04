/* Runs before first paint: flags for CSS so hidden-until-revealed states never flash. External file on purpose (CSP). */
(function (d) {
  var h = d.documentElement;
  h.classList.add('js');
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) h.classList.add('motion');
  if (matchMedia('(hover: none)').matches) h.classList.add('touch');
  // The visitor's own system first among the download keys.
  var ua = navigator.userAgent;
  h.dataset.os = /Macintosh|Mac OS X/.test(ua) && !/iPhone|iPad/.test(ua) ? 'mac' : /Linux|X11/.test(ua) && !/Android/.test(ua) ? 'linux' : 'win';
  setTimeout(function () {
    if (!h.dataset.ready) h.classList.remove('motion');
  }, 4000);
})(document);
