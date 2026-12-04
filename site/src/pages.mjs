// The pages themselves, as plain template strings.

import { DONATE, GAME_URL, PLATFORMS, REPO } from "./config.mjs";
import { esc } from "./md.mjs";
import { pageShell, u, wordmark } from "./layout.mjs";
import { downloadLine, downloadRows, homeDownload, latestStable } from "./releases.mjs";

const NEEDS_OMSI = `<b>openMapper needs an installed OMSI&nbsp;2</b> (Steam or retail): maps are built from its
content. The original folder is never written to. Maps and imported assets go into openOMSI's content folder,
which the game reads before the installation.`;

const EARLY = `<b>Early release: expect bugs.</b> Things may be missing, broken or change between versions. Report
problems in <a href="https://github.com/${REPO}/issues">Issues</a>. Keep a copy
of a map you care about: saving keeps the last ten versions, but a copy is cheaper than a regret.`;

// ------------------------------------------------------------------------------------------------
export function homePage(ctx) {
  const { groups } = ctx;
  const dl = homeDownload(ctx.gh);
  const docLinks = groups.map((g) => `<div><h3>${esc(g.title)}</h3><ul>${g.items.slice(0, 4).map((d) => `<li><a href="${u(d.url)}">${esc(d.title)}</a></li>`).join("")}</ul></div>`).join("");
  const shots = ctx.screenshots.length
    ? `<section class="shots" aria-label="Screenshots">${ctx.screenshots.map((s) => `<figure><a href="${u(s.url)}"><img src="${u(s.url)}" alt="${esc(s.alt)}" loading="lazy"></a>${s.caption ? `<figcaption>${esc(s.caption)}</figcaption>` : ""}</figure>`).join("")}</section>`
    : "";
  const body = `<main id="main" class="wrap home-main" data-latest="${esc(ctx.gh?.latest || "")}">
<div class="home-text">
  <header class="intro">
    <h1 class="wordmark">${wordmark(52)}</h1>
    <p class="lead">A simple map editor for <a href="${GAME_URL}">openOMSI</a>, the from-scratch recreation of the bus simulator OMSI&nbsp;2. Draw roads with a couple of clicks, place buildings and trees from a visual catalogue, shape and paint the ground, and drive your map in openOMSI with a single key. Built for anyone to pick up, not just experienced map makers.</p>
    <p class="status"><span id="home-version">${dl.version}</span><span>Windows, macOS and Linux, x64 and ARM64</span><span class="warn">Early release: expect bugs</span></p>
    <aside class="notice" role="note"><p>${NEEDS_OMSI}</p></aside>
    <p class="cta"><a class="btn primary" href="${u("download/")}">Download openMapper</a><a class="btn" href="${u("docs/tutorial/")}">Your first map</a><a class="btn quiet" href="https://github.com/${REPO}">Source code</a></p>
  </header>
  ${shots}

  <section class="about" aria-labelledby="h-about">
    <h2 id="h-about">What it does</h2>
    <ul class="about-list">
      <li><b>Roads and junctions.</b> Two clicks make a road; junctions, traffic lights, crossings, switches and roundabouts come by themselves. Bus pockets with one tick and a click on the road. Complex junctions are drawn from above out of small splines, put on the map as they are or saved as custom junctions the automatic ones use. <a href="${u("docs/tutorial/#2-roads")}">Roads in the tutorial</a></li>
      <li><b>Objects and plants.</b> A visual catalogue of your installation's buildings, trees and splines, lining up with roads, and a plant brush. <a href="${u("docs/tutorial/#4-things-on-the-map")}">Things on the map</a></li>
      <li><b>Terrain and paint.</b> Sculpting brushes, ramps, height maps, ground texture painting, tiles and water. <a href="${u("docs/tutorial/#3-ground")}">Ground</a></li>
      <li><b>Real places.</b> Satellite imagery, terrain heights and OpenStreetMap: roads, stops, lines, buildings, trees and water. <a href="${u("docs/tutorial/#7-a-real-place")}">A real place</a>, <a href="${u("docs/street-model/")}">streets from OpenStreetMap</a></li>
      <li><b>Lines and traffic.</b> Timetable, tours, depot files, AI traffic and paths. <a href="${u("docs/tutorial/#6-a-line-and-its-timetable")}">A line and its timetable</a></li>
      <li><b>Your own models.</b> Import glTF, FBX, OBJ and more, edit meshes, make materials and PBR maps, export.</li>
      <li><b>Scripts.</b> The map's Lua scripts for openOMSI as a project in a small IDE, with completion of the game's API and checks as you type, run and debugged in the editor with breakpoints and steps, and built into a shareable <code>.oop</code>.</li>
      <li><b>Trolleybus wire.</b> Overhead wire with sections, insulators and switches, shown on the map with your own wire spline, masts, frogs and insulators named in a kit.</li>
      <li><b>Together and with history.</b> Several people edit one map at once, on the local network or from anywhere. Every save is kept as a version, with branches you can compare and merge. <a href="${u("docs/collaboration/")}">Multiplayer editing</a></li>
      <li><b>Check and drive.</b> A map check, the game's own checks, safe saving with earlier versions, and a test drive in openOMSI on one key (<kbd>F5</kbd>). <a href="${u("docs/tutorial/#8-check-save-drive")}">Check, save, drive</a></li>
    </ul>
    <p class="get-links">The whole list: <a href="${u("docs/features/")}">everything it can do</a>. What changed lately: <a href="${u("changelog/")}">the changelog</a>.</p>
  </section>

  <section class="about" aria-labelledby="h-built">
    <h2 id="h-built">How it is built</h2>
    <ul class="about-list">
      <li><b>Rust, written from scratch for openOMSI.</b> Rendering with wgpu (Metal, Vulkan, Direct3D&nbsp;12 or GL), the same revision openOMSI uses. The interface is egui, laid out like a classic desktop editor in a dark or a light theme.</li>
      <li><b>The game's own code for the game's files.</b> Maps, tiles, terrain, scenery objects, splines, models and textures are read and built with openOMSI's own crates, so a spline's mesh is made exactly as in the game.</li>
      <li><b>Saved in OMSI&nbsp;2's format.</b> UTF-16 with CR LF, tiles at <code>[version] 14</code>, <code>.map.terrain</code> files and A8 DDS painting masks. Tests check that the written tiles read back through openOMSI's own parser.</li>
    </ul>
  </section>

  <section class="community" aria-labelledby="h-comm">
    <h2 id="h-comm">Community and support</h2>
    <p>Questions, bugs and wishes go to <a href="https://github.com/${REPO}/issues">Issues</a>, and pull requests are welcome (see <a href="https://github.com/${REPO}/blob/main/CONTRIBUTING.md">CONTRIBUTING.md</a>). openMapper is made by volunteers and is free and open source under the GNU AGPL v3. If it helps you, you can support the work on ${DONATE.map((d) => `<a href="${d.url}" rel="noopener">${esc(d.name)}</a>`).join(" or ")}.</p>
  </section>
</div>

<div class="home-rail">
  <aside class="panel get" aria-labelledby="h-get">
    <h2 id="h-get">Download</h2>
    <div class="hero-dls" id="hero-download">${dl.button}</div>
    <p class="get-version muted" id="get-version">${dl.info}</p>
    <ul class="get-others" id="get-others">${dl.others}</ul>
    <p class="get-links"><a href="${u("download/")}">All downloads and installing</a> · <a href="https://github.com/${REPO}/releases">Releases on GitHub</a></p>
  </aside>

  <section class="panel" aria-labelledby="h-rel">
    <h2 id="h-rel">Latest release</h2>
    <div class="gh rel-notes" id="home-notes">${dl.notes}</div>
    <p class="get-links"><a href="${u("changelog/")}">The whole changelog</a></p>
  </section>

  <section class="panel" aria-labelledby="h-docs">
    <h2 id="h-docs">Documentation</h2>
    <div class="doc-cols">${docLinks}</div>
    <p class="get-links"><a href="${u("docs/")}">All documents</a> · press <kbd>/</kbd> to search</p>
  </section>
</div>
</main>`;
  return pageShell({ title: "", path: "/", body, bodyClass: "home", scripts: ["data.js", "dynamic.js"], assetVersion: ctx.v });
}

// ------------------------------------------------------------------------------------------------
export function downloadPage(ctx) {
  const rel = latestStable(ctx.gh);
  const line = rel ? downloadLine(rel)
    : `The release list could not be read when this page was built. Every file is on <a href="https://github.com/${REPO}/releases/latest">GitHub</a>.`;
  const body = `<main id="main" class="wrap page" data-page="download" data-latest="${esc(ctx.gh?.latest || "")}">
  <header class="page-head">
    <h1>Download openMapper</h1>
    <p class="lead">Builds for Windows, macOS and Linux, each for x64 and ARM64, made by GitHub Actions from the source for every release. New to it? <a href="${u("docs/tutorial/")}">Your first map</a> walks you from an empty window to a map you can drive.</p>
  </header>

  <aside class="notice" role="note"><p>${NEEDS_OMSI} To drive your map, install <a href="${GAME_URL}">openOMSI</a> as well.</p></aside>
  <aside class="notice notice-warn" role="note"><p>${EARLY}</p></aside>

  <p class="release-line" id="dl-version" aria-live="polite">${line}</p>

  <section aria-labelledby="h-builds">
    <h2 id="h-builds">openMapper</h2>
    <div class="dl-list" id="dl-builds">${rel ? downloadRows(rel, PLATFORMS) : ""}</div>
  </section>

  <section aria-labelledby="install" class="install">
    <h2 id="install">Installing</h2>
    <div class="install-grid">
      <div id="os-windows"><h3>Windows</h3>
        <p>Run the <code>-setup.exe</code>: it installs openMapper for you alone (no administrator rights), adds a Start menu entry and a desktop shortcut, and <i>Settings, Apps</i> removes it again. Or unpack the <i>Portable .zip</i> and run <code>openmapper.exe</code>: nothing else is needed either way.</p>
        <p>Almost every PC is <b>x64</b>; <b>ARM64</b> is only for Snapdragon laptops.</p></div>
      <div id="os-macos"><h3>macOS</h3>
        <p>Open the <code>.dmg</code> and drag <code>openMapper</code> onto Applications. The <code>.zip</code> holds the same <code>openMapper.app</code>. <b>Apple silicon</b> is for M1 and newer, <b>Intel</b> for older Macs.</p>
        <p>The app is not notarised: the first time, right-click it and choose <i>Open</i> (or <i>System Settings, Privacy &amp; Security, Open Anyway</i>).</p></div>
      <div id="os-linux"><h3>Linux</h3>
        <p>Unpack the archive and run <code>./openmapper</code>. <code>openmapper.desktop</code> and the icon are in the folder for a menu entry.</p>
        <p>It needs <b>GTK&nbsp;3</b> for the file dialogs and a Vulkan or OpenGL driver.</p></div>
    </div>
    <h3>Updates and checksums</h3>
    <ul class="tight">
      <li>openMapper looks for a new version when it starts. <b>Help, Updates…</b> chooses whether it offers each one (the default), installs it and restarts by itself, or never looks. A download is checked against the release's <code>SHA256SUMS</code> before the program is replaced.</li>
      <li>Each release lists the checksums of all its files in <code>SHA256SUMS</code>. Every version and its files: <a id="dl-github" href="${rel?.html_url || `https://github.com/${REPO}/releases/latest`}">GitHub</a>. What changed in each: <a href="${u("changelog/")}">Changelog</a>.</li>
      <li>To build it yourself: install Rust, clone <a href="https://github.com/${REPO}">the repository</a> and run <code>cargo run --release</code>.</li>
    </ul>
  </section>
</main>`;
  return pageShell({
    title: "Download",
    description: "Download openMapper, the map editor for openOMSI, for Windows, macOS and Linux.",
    path: "/download/", body, scripts: ["data.js", "dynamic.js"], assetVersion: ctx.v,
  });
}

// ------------------------------------------------------------------------------------------------
export function notFoundPage(ctx) {
  const body = `<main id="main" class="wrap page">
  <header class="page-head">
    <h1>There is nothing at this address</h1>
    <p class="lead">The page may have moved when the site was rebuilt. Search the documentation, or start from the list.</p>
    <p class="actions"><button class="btn primary" type="button" data-search-open hidden>Search the docs</button>
    <a class="btn" href="${u("docs/")}">All documentation</a><a class="btn quiet" href="${u("")}">Home</a></p>
  </header>
</main>`;
  return pageShell({ title: "Not found", path: "/404.html", body, noindex: true, assetVersion: ctx.v });
}

export function privacyPage(ctx) {
  const body = `<main id="main" class="wrap page prose-page"><article class="doc"><div class="doc-body">
<h1 id="privacy">Privacy</h1>
<p class="lead">openMapper is a program on your computer. It has no account, no advertising and no analytics, and it sends nothing about you or your maps to the project. This page lists every case where something leaves your computer.</p>

<h2 id="the-program">The program</h2>
<p>Your maps, settings, logs and imported assets stay on your computer, in OMSI&nbsp;2's and openOMSI's folders and in openMapper's own settings. A crash is written into the local log and nowhere else.</p>
<h3 id="updates">Looking for updates</h3>
<p>When it starts, openMapper asks GitHub's API for the newest release, and downloads it from GitHub when you agree (or by itself, if you chose so). <b>Help, Updates…</b> turns this off. Like any web server, GitHub sees your IP address; see <a href="https://docs.github.com/site-policy/privacy-policies/github-general-privacy-statement">GitHub's privacy statement</a>.</p>
<h3 id="real-places">Real places</h3>
<p>Satellite imagery, terrain heights, OpenStreetMap data and the place search are fetched only when you use them, from the source you choose (for example Esri, Google, Mapbox, MapTiler, a national geoportal, OpenStreetMap's Overpass and Nominatim services, or the terrain tiles on Amazon's open data). A request names the area it is for and, for a source that needs one, carries your own key for it. Keys stay in openMapper's settings on your computer and go only to the source they are for. Each source's own privacy policy applies.</p>
<h3 id="multiplayer">Multiplayer editing</h3>
<p>When you host or join a map, the map, its edits and each person's name, cursor, tool and selection go between the people in the session, directly on the local network or, with <i>Others anywhere can join</i>, through a Cloudflare quick tunnel, which Cloudflare carries. The password itself is never sent. Cloudflare's <code>cloudflared</code> program is downloaded the first time the tunnel is used. See <a href="${u("docs/collaboration/")}">Multiplayer editing</a> for what is shared and how it is protected.</p>

<h2 id="this-website">This website</h2>
<p>These pages are served by GitHub Pages, which, like any web server, sees your IP address and the pages you open (see GitHub's privacy statement above). The site sets no cookies and has no analytics. Your browser remembers the colour theme you pick and keeps GitHub's answer about the latest release for a few minutes; both stay in your browser. The home and download pages ask GitHub's API from your browser whether a release is newer than the page.</p>

<h2 id="community">Community services</h2>
<p>GitHub and the donation sites (Buy Me a Coffee, Ko-fi) are run by their companies under their own privacy policies. What you post there is public or shared as those services say.</p>

<h2 id="contact">Questions</h2>
<p>Ask in <a href="https://github.com/${REPO}/issues">Issues</a>. Please do not post personal information in public channels or issues; a security problem is reported privately, as <a href="https://github.com/${REPO}/blob/main/SECURITY.md">SECURITY.md</a> describes.</p>
</div></article></main>`;
  return pageShell({
    title: "Privacy",
    description: "How openMapper and this website handle information.",
    path: "/privacy/", body, assetVersion: ctx.v,
  });
}

// ------------------------------------------------------------------------------------------------
// Documentation

export function docsIndexPage(groups, ctx) {
  const cards = (g) =>
    g.items.map((d) => {
      const chapters = d.pages.length > 1 ? `${d.pages.length - 1} chapters` : "";
      return `<li><a class="doc-card" href="${u(d.url)}"><b>${esc(d.title)}</b><span>${esc(d.summary)}</span><small>${[chapters, `${readMin(d)} min read`].filter(Boolean).join(" · ")}</small></a></li>`;
    }).join("");
  const sections = groups.map((g) => `<section aria-labelledby="g-${g.id}"><h2 id="g-${g.id}">${esc(g.title)} <small>${esc(g.blurb)}</small></h2>
    <ul class="doc-cards">${cards(g)}</ul></section>`).join("\n");
  const start = [
    ["Make your first map", "docs/tutorial/", "An empty map, roads, ground, stops, a line, a check and a drive."],
    ["Build a real place", "docs/tutorial/#7-a-real-place", "Satellite imagery, terrain heights and OpenStreetMap."],
    ["Look up a tool", "docs/features/", "Every tool and feature, and every key."],
    ["Edit together", "docs/collaboration/", "Host a map, join one, and what is shared."],
  ].map(([t, h, d]) => `<a class="start-card" href="${u(h)}"><b>${t}</b><span>${d}</span></a>`).join("");
  const body = `<main id="main" class="wrap page">
  <header class="page-head">
    <h1>Documentation</h1>
    <p class="lead">Written next to the code and published from the repository, so it describes the version on <code>main</code>. Press <kbd>/</kbd> to search all of it.</p>
  </header>
  <div class="start-cards">${start}</div>
  ${sections}
</main>`;
  return pageShell({
    title: "Documentation", description: "The openMapper documentation: a tutorial, every feature, multiplayer editing and the roadmap.",
    path: "/docs/", body, scripts: [], assetVersion: ctx.v,
  });
}

export const readMin = (doc) => Math.max(1, Math.round(doc.words / 220));
const pageMin = (p) => Math.max(1, Math.round(p.text.split(/\s+/).length / 220));

function navTree(groups, current) {
  const curDoc = current.doc;
  return groups.map((g) => {
    return `<section class="nav-group"><h2>${esc(g.title)}</h2><ul>${g.items.map((d) => {
      const active = d === curDoc;
      const head = `<a href="${u(d.url)}"${active && current.kind !== "chapter" && current.kind !== "section" ? ' aria-current="page"' : ""}>${esc(d.title)}</a>`;
      let sub = "";
      if (active && d.pages.length > 1) {
        const chapters = d.pages[0].children;
        sub = `<ul class="nav-sub">${chapters.map((c) => {
          const here = c === current || c.children.includes(current);
          const kids = here && c.children.length
            ? `<ul class="nav-sub">${c.children.map((s) => `<li><a href="${u(s.url)}"${s === current ? ' aria-current="page"' : ""}>${esc(s.title)}</a></li>`).join("")}</ul>` : "";
          return `<li><a href="${u(c.url)}"${c === current ? ' aria-current="page"' : ""}>${esc(c.title)}</a>${kids}</li>`;
        }).join("")}</ul>`;
      }
      return `<li${active ? ' class="is-open"' : ""}>${head}${sub}</li>`;
    }).join("")}</ul></section>`;
  }).join("");
}

function tocOf(page) {
  const lo = page.level + 1, hi = page.level + page.doc.tocDepth;
  const hs = page.headings.filter((h) => h.level >= lo && h.level <= hi);
  if (hs.length < 2) return "";
  return hs.map((h) => `<li class="lv${h.level - lo + 1}"><a href="#${esc(h.id)}">${esc(h.text)}</a></li>`).join("");
}

export function docPage(page, ctx) {
  const doc = page.doc;
  const toc = tocOf(page);
  const crumbs = [`<a href="${u("docs/")}">Docs</a>`];
  if (doc.group.title !== doc.title) crumbs.push(`<span>${esc(doc.group.title)}</span>`);
  if (page.kind === "chapter" || page.kind === "section") crumbs.push(`<a href="${u(doc.url)}">${esc(doc.title)}</a>`);
  if (page.kind === "section") crumbs.push(`<a href="${u(page.parent.url)}">${esc(page.parent.title)}</a>`);
  const isDocRoot = page.kind === "single" || page.kind === "overview";
  const lead = isDocRoot ? (doc.summary || "") : "";
  const edit = `https://github.com/${REPO}/edit/main/${doc.srcPath}`;
  const meta = [
    `${isDocRoot ? readMin(doc) : pageMin(page)} min read`,
    `<a href="${edit}" class="ext">Edit this page</a>`,
    `<code>${esc(doc.srcPath)}</code>`,
  ].map((m) => `<span>${m}</span>`).join("");

  let chapterList = "";
  if (page.kind === "overview") {
    chapterList = `<h2 id="chapters">Chapters</h2><ol class="doc-cards chapter-cards">${page.children.map((c, i) => {
      const first = c.sections[0]?.text?.slice(0, 150) || "";
      return `<li><a class="doc-card" href="${u(c.url)}"><b>${i + 1}. ${esc(c.title)}</b><span>${esc(first)}${first.length >= 150 ? "…" : ""}</span><small>${pageMin(c)} min read</small></a></li>`;
    }).join("")}</ol>`;
  } else if (page.kind === "chapter" && page.children.length) {
    chapterList = `<h2 id="sections">In this chapter</h2><ul class="section-list">${page.children.map((c) =>
      `<li><a href="${u(c.url)}">${esc(c.title)}</a><span class="num">${pageMin(c)} min</span></li>`).join("")}</ul>`;
  }

  const pn = (p, dir) => !p ? "" : `<a class="pn pn-${dir}" href="${u(p.url)}"><span>${dir === "prev" ? "Previous" : "Next"}</span><b>${esc(p.title)}</b>${p.doc !== doc ? `<small>${esc(p.doc.title)}</small>` : ""}</a>`;

  const body = `<div class="docs-layout">
  <nav class="docs-nav" id="docs-nav" aria-label="Documentation"><div class="nav-head"><a href="${u("docs/")}">All documentation</a><button type="button" class="nav-close" data-nav-close aria-label="Close the menu">&times;</button></div>${navTree(ctx.groups, page)}</nav>
  <div class="nav-scrim" data-nav-close aria-hidden="true"></div>
  <script src="${u("assets/js/nav.js")}?v=${ctx.v}"></script>
  <main id="main" class="docs-main">
    <div class="docs-bar"><button class="nav-toggle" type="button" data-nav-toggle aria-expanded="false" aria-controls="docs-nav" hidden><span class="burger" aria-hidden="true"></span>Menu</button><span class="docs-bar-title">${esc(doc.title)}</span></div>
    <article class="doc">
      <header class="doc-head">
        <p class="crumbs">${crumbs.join(" <i>/</i> ")}</p>
        <h1${page.id ? ` id="${esc(page.id)}"` : ""}>${esc(page.title)}</h1>
        ${lead ? `<p class="lead">${esc(lead)}</p>` : ""}
        <p class="meta">${meta}</p>
        ${toc ? `<details class="toc-m"><summary>On this page</summary><ol>${toc}</ol></details>` : ""}
      </header>
      <div class="doc-body">
        ${page.html}
        ${chapterList}
      </div>
      <nav class="prevnext" aria-label="Previous and next page">${pn(page.prev, "prev")}${pn(page.next, "next")}</nav>
      <p class="doc-foot muted">Something wrong or missing? <a href="${edit}" class="ext">Fix it on GitHub</a> or <a href="https://github.com/${REPO}/issues/new" class="ext">open an issue</a>.</p>
    </article>
  </main>
  <aside class="docs-toc" aria-label="On this page">${toc ? `<h2>On this page</h2><ol>${toc}</ol>` : ""}</aside>
</div>`;
  const desc = (isDocRoot ? doc.summary : page.sections[0]?.text?.slice(0, 160)) || doc.summary;
  return pageShell({
    title: page.kind === "single" || page.kind === "overview" ? doc.title : `${page.title} · ${doc.title}`,
    description: desc,
    path: page.url,
    body, bodyClass: "docs", scripts: [], assetVersion: ctx.v,
  });
}
