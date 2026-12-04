// What the site knows about the project: where it lives, where it is published, how the
// documentation is grouped and which builds exist. Titles and summaries not given here are read
// from the Markdown itself.

export const REPO = "turbo-devv/openMapper";
export const GAME_URL = "https://github.com/turbo-devv/openOMSI-fork";
export const DONATE = [
  { name: "Buy Me a Coffee", url: "https://buymeacoffee.com/usonskyyy" },
  { name: "Ko-fi", url: "https://ko-fi.com/usonance" },
];

// Where the site is served. GitHub Pages puts a project site under /<repository>/, so every
// address the site writes starts with BASE. For a custom domain at its root, build with
// SITE_BASE=/ SITE_ORIGIN=https://example.org (or change the defaults here).
const norm = (b) => ("/" + String(b).replace(/^\/+|\/+$/g, "") + "/").replace(/^\/\/$/, "/");
export const BASE = norm(process.env.SITE_BASE ?? "/openMapper/");
export const SITE_ORIGIN = (process.env.SITE_ORIGIN ?? "https://turbo-devv.github.io").replace(/\/+$/, "");
export const SITE_URL = SITE_ORIGIN + BASE.replace(/\/$/, "");

// A document is split into one page per `##` chapter when it is longer than this (bytes).
export const SPLIT_BYTES = 26000;
// ... and a chapter that is still longer than this is split again at its `###` sections.
export const SPLIT_CHAPTER_BYTES = 28000;

// Documentation, by who reads it and why. `file` is docs/<file>.md unless `src` names another file
// of the repository; `slug` is the address under /docs/ unless `url` gives a whole one.
// `split: false` keeps a long document on one page; `toc: 1` lists only its `##` headings.
export const DOC_GROUPS = [
  {
    id: "start",
    title: "Getting started",
    blurb: "From an empty window to a map you drive.",
    docs: [
      { file: "TUTORIAL", slug: "tutorial", title: "Your first map", summary: "From an empty window to a map you can drive in service in openOMSI." },
    ],
  },
  {
    id: "reference",
    title: "Reference",
    blurb: "Every tool, every key.",
    docs: [
      { file: "FEATURES", slug: "features", title: "Everything it can do", summary: "Every tool and feature of the editor, and the controls." },
      { file: "COLLABORATION", slug: "collaboration", title: "Multiplayer editing", summary: "Several people editing one map at once: hosting, joining, conflicts and security." },
      { file: "street-model", slug: "street-model", title: "Streets from OpenStreetMap", summary: "How OpenStreetMap data is turned into OMSI roads, layer by layer." },
    ],
  },
  {
    id: "project",
    title: "The project",
    blurb: "Plans and changes.",
    docs: [
      { file: "ROADMAP", slug: "roadmap", title: "Road to 1.0", summary: "Where openMapper stands and what is planned before 1.0." },
      { file: "CHANGELOG", src: "CHANGELOG.md", url: "/changelog/", title: "Changelog", summary: "What changed in each version.", split: false, toc: 1 },
    ],
  },
];
// docs/*.md that are not published (notes for the people working on the code)
export const UNPUBLISHED_DOCS = ["REFACTOR"];

// Screenshots for the home page: files of the repository, copied into the site when it is built.
// (None are in the repository yet; add e.g. { file: "assets/screenshots/roads.png", alt: "..." }.)
export const SCREENSHOTS = [];

// Downloads: a release's files are openMapper-<version>-<key><suffix>. The first suffix found is the
// main download, the second (when there is one) the alternative.
export const PLATFORMS = [
  { key: "windows-x64", files: ["-setup.exe", ".zip"], alt: "Portable .zip", name: "Windows", arch: "x64", note: "Windows 10 or 11", os: "windows" },
  { key: "windows-arm64", files: ["-setup.exe", ".zip"], alt: "Portable .zip", name: "Windows", arch: "ARM64", note: "Snapdragon laptops, Windows 11", os: "windows-arm" },
  { key: "macos-arm64", files: [".dmg", ".zip"], alt: "App in a .zip", name: "macOS", arch: "Apple silicon", note: "M1 or newer, macOS 11 or newer", os: "mac" },
  { key: "macos-x64", files: [".dmg", ".zip"], alt: "App in a .zip", name: "macOS", arch: "Intel", note: "macOS 11 or newer", os: "mac-intel" },
  { key: "linux-x64", files: [".tar.gz"], name: "Linux", arch: "x86-64", note: "GTK 3, Vulkan or OpenGL", os: "linux" },
  { key: "linux-arm64", files: [".tar.gz"], name: "Linux", arch: "ARM64", note: "GTK 3, Vulkan or OpenGL", os: "linux-arm" },
];

// Links in the documents and release notes that point at the project's old homes are rewritten
// to its current ones; a link to anything else there is dropped (its text is kept).
export const LINK_REWRITES = [
  [/https?:\/\/github\.com\/openOMSI-org\/openMapper\b/gi, `https://github.com/${REPO}`],
  [/https?:\/\/github\.com\/openOMSI-org\/openOMSI\b(?!-)/gi, GAME_URL],
  [/https?:\/\/(www\.)?openomsi\.org\/?[^\s)"'<>]*/gi, GAME_URL],
  [/\bopenOMSI-org\/openMapper\b/g, REPO],
];

// ... and the build fails (with --check) when any of these is still in a page it wrote.
export const FORBIDDEN = [/openomsi\.org/i, /openOMSI-org/i, /\u2014/];
