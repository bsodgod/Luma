// Before the first paint: the light or dark that was picked here.
try { const light = localStorage.getItem("light"); if (light) document.documentElement.dataset.light = light; } catch {}
