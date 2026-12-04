// The live parts of the home and download pages.
//
// These pages are written complete when the site is built (src/releases.mjs): the latest version,
// the download buttons and the release notes are in the HTML, and the visitor's system is picked by
// the style sheet (theme.js sets html[data-os]). Nothing here blanks or waits: it only asks GitHub in
// the background whether a release is newer than the build (or, when the build could not read
// GitHub, which one is the latest), and redraws the parts that changed. GitHub limits visitors to 60
// requests an hour and sometimes answers with an error page; then the page simply stays as it was.
(() => {
  const { REPO, PLATFORMS } = window.OM;
  const base = document.body.dataset.base || "/";
  const $ = (s, el = document) => el.querySelector(s);
  const esc = (t) => String(t ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
  const mb = (n) => `${(n / 1048576).toFixed(0)} MB`;
  const date = (s) => new Date(s).toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });
  const newer = (a, b) => {
    const x = a.replace(/^v/, "").split(".").map(Number), y = b.replace(/^v/, "").split(".").map(Number);
    for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
    return false;
  };
  const built = () => document.querySelector("main")?.dataset.latest || "";

  async function live(path) {
    const key = `gh:${path}`;
    try { const c = JSON.parse(sessionStorage.getItem(key) || "null"); if (c && Date.now() - c.t < 300000) return c.v; } catch {}
    const r = await fetch(`https://api.github.com/repos/${REPO}/${path}`, { headers: { Accept: "application/vnd.github.html+json" } });
    if (!r.ok) throw new Error(`GitHub answered ${r.status}.`);
    const v = await r.json();
    try { sessionStorage.setItem(key, JSON.stringify({ t: Date.now(), v })); } catch {}
    return v;
  }
  // the latest release when the page was built without one, or GitHub knows a newer one; else null
  async function fresher() {
    try {
      const rel = await live("releases/latest");
      if (!rel.tag_name || (built() && !newer(rel.tag_name, built()))) return null;
      return { ...rel, assets: (rel.assets || []).map((a) => ({ name: a.name, size: a.size, browser_download_url: a.browser_download_url })) };
    } catch { return null; }
  }
  const asset = (rel, p) => {
    const v = rel.tag_name.replace(/^v/, "");
    const found = p.files.map((s) => (rel.assets || []).find((a) => a.name === `openMapper-${v}-${p.key}${s}`) || null);
    return { main: found.find(Boolean) || null, alt: found[0] && found[1] ? found[1] : null };
  };
  const extOf = (name) => (name.match(/(\.tar\.gz|\.[a-z0-9]+)$/i) || [""])[0];

  // ---- home
  async function home() {
    const rel = await fresher();
    if (!rel) return;
    const v = rel.tag_name.replace(/^v/, "");
    $("#home-version").textContent = `Latest release ${v}`;
    $("#get-version").textContent = `Version ${v}, ${date(rel.published_at)}`;
    const buttons = [`<a class="btn primary wide hero-dl" data-for="any" href="${base}download/">Download ${esc(v)}</a>`];
    const others = [];
    for (const p of PLATFORMS) {
      const a = asset(rel, p).main;
      if (!a) continue;
      buttons.push(`<a class="btn primary wide hero-dl" data-for="${esc(p.os)}" href="${esc(a.browser_download_url)}" title="${esc(a.name)}">Download for ${esc(p.name)} (${esc(p.arch)})</a>`);
      others.push(`<li data-os="${esc(p.os)}"><a href="${esc(a.browser_download_url)}">${esc(p.name)} ${esc(p.arch)}</a><span class="num">${mb(a.size)}</span></li>`);
    }
    $("#hero-download").innerHTML = buttons.join("");
    $("#get-others").innerHTML = others.join("");
    // (the notes are written into the page when the site is built; until then, GitHub has them)
    if (rel.html_url) $("#home-notes").innerHTML = `<p>Version ${esc(v)} is out since the site was last built. <a href="${esc(rel.html_url)}" rel="noopener">Its release notes are on GitHub.</a></p>`;
  }

  // ---- download
  async function download() {
    const rel = await fresher();
    if (!rel) return;
    const v = rel.tag_name.replace(/^v/, "");
    const sums = (rel.assets || []).find((a) => a.name === "SHA256SUMS");
    $("#dl-version").innerHTML = `Version <b>${esc(v)}</b> · ${date(rel.published_at)} · <a href="${base}changelog/">what changed</a>${sums ? ` · <a href="${esc(sums.browser_download_url)}">SHA256SUMS</a>` : ""}`;
    if (rel.html_url) $("#dl-github").href = rel.html_url;
    $("#dl-builds").innerHTML = PLATFORMS.map((p) => {
      const a = asset(rel, p);
      return `<div class="dl-row" data-os="${esc(p.os || "")}"><div class="dl-name">${esc(p.name)}<small>${esc(p.arch)}<span class="yours"> · your system</span></small></div>
        <div class="dl-note">${esc(p.note)}${a.main ? `<span class="num muted">${mb(a.main.size)}</span>` : ""}</div>
        <div class="dl-actions">${a.main ? `<a class="btn dl-main" href="${esc(a.main.browser_download_url)}" download>Download ${esc(extOf(a.main.name))}</a>` : `<span class="muted">Not in this release</span>`}${a.alt ? `<a class="btn" href="${esc(a.alt.browser_download_url)}" download>${esc(p.alt || extOf(a.alt.name))}</a>` : ""}</div></div>`;
    }).join("");
  }

  const page = document.querySelector("main")?.dataset.page;
  if (document.body.classList.contains("home")) home();
  else if (page === "download") download();
})();
