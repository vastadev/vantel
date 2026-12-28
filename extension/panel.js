const $ = (i) => document.getElementById(i);
const SESION = { permissions: ["cookies"], origins: ["<all_urls>"] };

chrome.storage.local.get(["todas", "error"]).then((g) => {
  $("todas").checked = !!g.todas;
  if (g.error) $("error").textContent = "No se pudo pasar a Vantel: " + g.error + ". Abre Vantel Descargas > Opciones > Conectar con el navegador.";
});
chrome.permissions.contains(SESION).then((si) => ($("sesion").checked = si));

$("todas").addEventListener("change", (e) => chrome.storage.local.set({ todas: e.target.checked }));
$("sesion").addEventListener("change", async (e) => {
  if (e.target.checked) e.target.checked = await chrome.permissions.request(SESION);
  else await chrome.permissions.remove(SESION);
});
