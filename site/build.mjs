// Builds the website into site/dist:  node build.mjs   (or: npm run build)
//
// Inputs: ../docs/*.md and ../CHANGELOG.md (the documentation), static/ (CSS, JS, fonts), a few files
//         of ../assets/ (logos, icon), and the releases on GitHub (cached in .cache/).
// Output: plain HTML files with real addresses (/openMapper/docs/tutorial/), a search index and a
//         sitemap. Every address starts with BASE (src/config.mjs), so the site works under
//         https://turbo-devv.github.io/openMapper/ as it is.
// No bundler, no framework: the pages work without JavaScript, which only adds search, filters and
// the live parts (the newest release).
//
//   --check    fail on a broken internal link or a forbidden string in a page
//   SITE_BASE=/ SITE_ORIGIN=https://example.org node build.mjs    (another address)
//   SITE_OFFLINE=1 node build.mjs                                  (no GitHub: the cache or nothing)

import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";
import { BASE, FORBIDDEN, PLATFORMS, REPO, SCREENSHOTS, SITE_ORIGIN } from "./src/config.mjs";
import { loadDocs, makeLinkResolver, scrub } from "./src/docs.mjs";
import { cleanHtml, loadGithub } from "./src/github.mjs";
import { createMarkdown } from "./src/md.mjs";
import { u } from "./src/layout.mjs";
import { docPage, docsIndexPage, downloadPage, homePage, notFoundPage, privacyPage } from "./src/pages.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(here, "..");
const out = path.join(here, "dist");
const cacheDir = path.join(here, ".cache");
const check = process.argv.includes("--check");

// a link that still leads to one of the project's old homes is dropped; its text stays
const unlinkOld = (html) => html.replace(/<a\s[^>]*href="[^"]*(?:openomsi\.org|openOMSI-org)[^"]*"[^>]*>([\s\S]*?)<\/a>/gi, "$1");

const write = (rel, data) => {
  const p = path.join(out, rel);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, data);
};
const copy = (from, to) => {
  const p = path.join(out, to);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.cpSync(path.join(root, from), p, { recursive: true });
};

fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(out, { recursive: true });

// ---- static assets (their hash is the cache-busting version); only the files the pages use are
// taken from the repository's assets/
fs.cpSync(path.join(here, "static"), path.join(out, "assets"), { recursive: true });
copy("assets/logos/openmapper-wordmark-light.svg", "assets/logos/openmapper-wordmark-light.svg");
copy("assets/logos/openmapper-wordmark-dark.svg", "assets/logos/openmapper-wordmark-dark.svg");
copy("assets/logos/social-preview.png", "assets/social-preview.png");
copy("assets/icons/app/openmapper.svg", "assets/icon.svg");
copy("assets/icons/app/openmapper-256.png", "assets/icon.png");
const hash = crypto.createHash("sha1");
for (const f of ["css/site.css", "js/site.js", "js/dynamic.js", "js/theme.js", "js/nav.js"]) hash.update(fs.readFileSync(path.join(here, "static", f)));
const v = hash.digest("hex").slice(0, 8);

// ---- the builds, for the scripts of the download list
write("assets/js/data.js", `// (generated from site/src/config.mjs)\nwindow.OM = ${JSON.stringify({ REPO, PLATFORMS })};\n`);

// ---- screenshots (src/config.mjs)
const screenshots = [];
for (const s of SCREENSHOTS) {
  if (!fs.existsSync(path.join(root, s.file))) { console.warn(`  ! screenshot ${s.file} is missing`); continue; }
  const to = `assets/screenshots/${path.basename(s.file)}`;
  copy(s.file, to);
  screenshots.push({ ...s, url: to });
}

console.log("Reading the documentation…");
const { docs, groups, order, byFile } = loadDocs({ repoRoot: root });
const ctx = { v, groups, screenshots };

// ---- GitHub's releases, baked in (see src/github.mjs)
console.log("Reading the releases from GitHub…");
const gh = await loadGithub(cacheDir);
if (gh) {
  // release notes link the repository's files: a document goes to its page here, anything else to GitHub
  const resolve = makeLinkResolver({ repoRoot: root, byFile });
  const notes = createMarkdown({ resolveLink: (href) => resolve(href, { doc: null }) });
  notes.set({ linkify: true });
  const releases = gh.releases.map((r) => {
    const { body, ...meta } = r;
    return r.tag_name === gh.latest ? { ...meta, body_html: unlinkOld(cleanHtml(notes.render(scrub(body), { doc: null }))) } : meta;
  });
  ctx.gh = { generated: gh.fetched, latest: gh.latest, releases };
  console.log(`  ${releases.length} releases, the latest ${gh.latest}`);
}

// ---- pages
const pages = [];
const emit = (urlPath, html, { sitemap = true } = {}) => {
  write(path.join(urlPath.replace(/^\//, ""), "index.html"), unlinkOld(html));
  if (sitemap) pages.push(urlPath);
};
emit("/", homePage(ctx));
emit("/download/", downloadPage(ctx));
emit("/docs/", docsIndexPage(groups, ctx));
for (const p of order) emit(p.url, docPage(p, ctx));
emit("/privacy/", privacyPage(ctx));
write("404.html", unlinkOld(notFoundPage(ctx)));

// ---- search index: one record per section of every page
const index = [];
for (const p of order) {
  for (const s of p.sections) {
    if (!s.text && !s.head) continue;
    index.push([p.url + (s.id && s.id !== p.id ? `#${s.id}` : ""), p.doc.title, p.title === p.doc.title ? "" : p.title, s.head === p.title && !s.row ? "" : s.head, s.text.slice(0, s.row ? 300 : 1400)]);
  }
}
write("assets/search-index.json", JSON.stringify(index));

// ---- sitemap (a project site has no robots.txt of its own: that lives at the domain's root)
write("sitemap.xml", `<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n${pages.map((p) => `<url><loc>${SITE_ORIGIN}${u(p)}</loc></url>`).join("\n")}\n</urlset>\n`);
// (GitHub Pages runs Jekyll on what it is given unless told not to)
write(".nojekyll", "");

// ---- checks: every internal address must lead to a file (and an anchor to an id), every address
// must stay under BASE, and no page may name the project's old homes
function walk(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? walk(path.join(dir, e.name)) : [path.join(dir, e.name)]));
}
const htmlFiles = walk(out).filter((f) => f.endsWith(".html"));
const idsOf = new Map(), bad = [];
for (const f of htmlFiles) idsOf.set(f, new Set([...fs.readFileSync(f, "utf8").matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])));
for (const f of htmlFiles) {
  const html = fs.readFileSync(f, "utf8");
  const where = path.relative(out, f);
  for (const re of FORBIDDEN) if (re.test(html)) bad.push(`${where}: contains ${re}`);
  for (const m of html.matchAll(/<(?:a|link|script|img)\s[^>]*?(?:href|src)="([^"]+)"/g)) {
    const href = m[1].replace(/&amp;/g, "&");
    if (/^(https?:|mailto:|javascript:|data:)/.test(href)) continue;
    const [p0, anchor] = href.replace(/\?[^#]*/, "").split("#");
    let target;
    if (!p0) target = f;
    else if (p0.startsWith("/")) {
      if (!p0.startsWith(BASE)) { bad.push(`${where}: ${href} (outside ${BASE})`); continue; }
      const abs = path.join(out, p0.slice(BASE.length));
      target = fs.existsSync(abs) && fs.statSync(abs).isDirectory() ? path.join(abs, "index.html") : abs;
    } else {
      const abs = path.join(path.dirname(f), p0);
      target = fs.existsSync(abs) && fs.statSync(abs).isDirectory() ? path.join(abs, "index.html") : abs;
    }
    if (!fs.existsSync(target)) { bad.push(`${where}: ${href} (no such file)`); continue; }
    if (anchor && target.endsWith(".html") && !idsOf.get(target)?.has(decodeURIComponent(anchor))) bad.push(`${where}: ${href} (no such anchor)`);
  }
}
const uniq = [...new Set(bad)];
console.log(`Wrote ${htmlFiles.length} pages, ${order.length} of them documentation (${docs.length} documents), index of ${index.length} sections, base ${BASE}.`);
if (uniq.length) {
  console.warn(`\n${uniq.length} problem(s):`);
  for (const b of uniq.slice(0, 60)) console.warn("  " + b);
  if (check) process.exit(1);
}
