// Pasa enlaces y descargas a Vantel Descargas. No lee paginas ni guarda nada: solo manda la direccion
// de lo que la persona pidio bajar.
const VANTEL = "com.vantel.descargas";

async function mandar(url, referer, nombre) {
  const m = { url, referer: referer || "", nombre: nombre || "", agente: navigator.userAgent, cookies: "" };
  // La sesion solo se manda si la persona lo permitio en el panel.
  if (await chrome.permissions.contains({ permissions: ["cookies"], origins: ["<all_urls>"] })) {
    const l = await chrome.cookies.getAll({ url });
    m.cookies = l.map((c) => `${c.name}=${c.value}`).join("; ");
  }
  const r = await chrome.runtime.sendNativeMessage(VANTEL, m);
  if (!r || !r.ok) throw new Error((r && r.error) || "Vantel no respondió");
}

const sirve = (u) => /^(https?|ftp|magnet):/i.test(u || "");

function menus() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "enlace", title: "Descargar con Vantel", contexts: ["link"] });
    chrome.contextMenus.create({ id: "medio", title: "Descargar esto con Vantel", contexts: ["image", "video", "audio"] });
  });
}
chrome.runtime.onInstalled.addListener(menus);
chrome.runtime.onStartup.addListener(menus);

async function avisar(error) {
  await chrome.action.setBadgeText({ text: error ? "!" : "✓" });
  await chrome.action.setBadgeBackgroundColor({ color: error ? "#d93025" : "#0f7b45" });
  await chrome.storage.local.set({ error: error ? String(error.message || error) : "" });
  setTimeout(() => chrome.action.setBadgeText({ text: "" }), 4000);
}

chrome.contextMenus.onClicked.addListener((i) => {
  const u = i.menuItemId === "medio" ? i.srcUrl : i.linkUrl;
  if (sirve(u)) mandar(u, i.pageUrl).then(() => avisar(), avisar);
});

// Con «Pasar todas las descargas»: se detiene la del navegador solo cuando Vantel ya la tiene.
chrome.downloads.onCreated.addListener(async (d) => {
  const { todas } = await chrome.storage.local.get("todas");
  const u = d.finalUrl || d.url;
  if (!todas || !sirve(u) || d.state !== "in_progress" || d.byExtensionId) return;
  try {
    await mandar(u, d.referrer, (d.filename || "").split(/[\\/]/).pop());
    await chrome.downloads.cancel(d.id);
    await chrome.downloads.erase({ id: d.id });
    avisar();
  } catch (e) {
    // Vantel no esta: sigue bajando el navegador, como siempre.
    avisar(e);
  }
});
