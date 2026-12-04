// Downloads as HTML, written when the site is built from the data src/github.mjs read. The pages
// open complete; static/js/dynamic.js only asks GitHub in the background whether something newer is
// out (or, when the build could not read GitHub at all, what the latest release is), and redraws.

import { PLATFORMS, REPO } from "./config.mjs";
import { esc } from "./md.mjs";
import { u } from "./layout.mjs";

export const mb = (n) => `${(n / 1048576).toFixed(0)} MB`;
export const date = (s) => new Date(s).toLocaleDateString("en-US", { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });
const ver = (tag) => tag.replace(/^v/, "");

export const latestStable = (gh) => gh?.releases.find((r) => r.tag_name === gh.latest) || null;

// a platform's files in a release: the main download and the alternative (when there is one)
export function asset(rel, p) {
  const v = ver(rel.tag_name);
  const found = p.files.map((s) => (rel.assets || []).find((a) => a.name === `openMapper-${v}-${p.key}${s}`) || null);
  return { main: found.find(Boolean) || null, alt: found[0] && found[1] ? found[1] : null };
}
const extOf = (name) => (name.match(/(\.tar\.gz|\.[a-z0-9]+)$/i) || [""])[0];
const sums = (rel) => (rel.assets || []).find((a) => a.name === "SHA256SUMS");

// ---- home: one big button per system (CSS shows the visitor's, see theme.js), the others listed
export function homeDownload(gh) {
  const rel = latestStable(gh);
  if (!rel) {
    return {
      version: "",
      button: `<a class="btn primary wide hero-dl" data-for="any" href="${u("download/")}">Download</a>`,
      info: "", others: "",
      notes: `<p class="muted">The release notes are on <a href="https://github.com/${REPO}/releases">GitHub</a>.</p>`,
    };
  }
  const v = ver(rel.tag_name);
  const buttons = [`<a class="btn primary wide hero-dl" data-for="any" href="${u("download/")}">Download ${esc(v)}</a>`];
  const others = [];
  for (const p of PLATFORMS) {
    const a = asset(rel, p).main;
    if (!a) continue;
    buttons.push(`<a class="btn primary wide hero-dl" data-for="${esc(p.os)}" href="${esc(a.browser_download_url)}" title="${esc(a.name)}">Download for ${esc(p.name)} (${esc(p.arch)})</a>`);
    others.push(`<li data-os="${esc(p.os)}"><a href="${esc(a.browser_download_url)}">${esc(p.name)} ${esc(p.arch)}</a><span class="num">${mb(a.size)}</span></li>`);
  }
  return {
    version: `Latest release ${esc(v)}`,
    button: buttons.join(""),
    info: `Version ${esc(v)}, ${date(rel.published_at)}`,
    others: others.join(""),
    notes: rel.body_html || `<p class="muted">No notes.</p>`,
  };
}

// ---- download page rows
export function downloadRows(rel, list) {
  return list.map((p) => {
    const a = asset(rel, p);
    return `<div class="dl-row" data-os="${esc(p.os || "")}"><div class="dl-name">${esc(p.name)}<small>${esc(p.arch)}<span class="yours"> · your system</span></small></div>
      <div class="dl-note">${esc(p.note)}${a.main ? `<span class="num muted">${mb(a.main.size)}</span>` : ""}</div>
      <div class="dl-actions">${a.main ? `<a class="btn dl-main" href="${esc(a.main.browser_download_url)}" download>Download ${esc(extOf(a.main.name))}</a>` : `<span class="muted">Not in this release</span>`}${a.alt ? `<a class="btn" href="${esc(a.alt.browser_download_url)}" download>${esc(p.alt || extOf(a.alt.name))}</a>` : ""}</div></div>`;
  }).join("");
}
export function downloadLine(rel) {
  const s = sums(rel);
  return `Version <b>${esc(ver(rel.tag_name))}</b> · ${date(rel.published_at)} · <a href="${u("changelog/")}">what changed</a>${s ? ` · <a href="${esc(s.browser_download_url)}">SHA256SUMS</a>` : ""}`;
}
