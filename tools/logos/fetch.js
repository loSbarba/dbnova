// Downloads the database logos (the SVGs as published, unmodified) into app/assets/logos/svg and writes
// logos.json (id, source, licence, link, colour) plus one HTML page per logo for rendering.
// usage: node fetch.js <app dir> <work dir> <si-data.json>
const fs = require("fs");
const path = require("path");
const { execFileSync } = require("child_process");

const [appDir, workDir, siData] = process.argv.slice(2);
const SI_VER = "16.38.0";
const DEV_VER = "2.18.0";
const si = JSON.parse(fs.readFileSync(siData, "utf8"));

// app driver id -> [collection, name in the collection]
const MAP = {
  sqlite: ["si", "sqlite"], postgres: ["si", "postgresql"], mysql: ["si", "mysql"], mariadb: ["si", "mariadb"],
  mongodb: ["si", "mongodb"], timescale: ["si", "timescale"], cockroach: ["si", "cockroachlabs"], tidb: ["si", "tidb"],
  duckdb: ["si", "duckdb"], snowflake: ["si", "snowflake"], redis: ["si", "redis"], cassandra: ["si", "apachecassandra"],
  elastic: ["si", "elasticsearch"], h2: ["si", "h2database"], neon: ["si", "neon"], supabase: ["si", "supabase"],
  cratedb: ["si", "cratedb"], planetscale: ["si", "planetscale"], singlestore: ["si", "singlestore"], doris: ["si", "apachedoris"],
  oceanbase: ["si", "oceanbase"], "clickhouse-my": ["si", "clickhouse"], ferretdb: ["si", "ferretdb"],
  sqlserver: ["dev", "microsoftsqlserver"], oracle: ["dev", "oracle"], firebird: ["dev", "firebird"],
  yugabyte: ["dev", "yugabytedb"], azuresql: ["dev", "azuresqldatabase"], cosmos: ["dev", "cosmosdb"],
};

const svgDir = path.join(appDir, "assets", "logos", "svg");
fs.mkdirSync(svgDir, { recursive: true });
fs.mkdirSync(path.join(workDir, "render"), { recursive: true });
const out = [];
for (const [id, [col, name]] of Object.entries(MAP)) {
  const url = col === "si"
    ? `https://cdn.jsdelivr.net/npm/simple-icons@${SI_VER}/icons/${name}.svg`
    : `https://cdn.jsdelivr.net/npm/devicon@${DEV_VER}/icons/${name}/${name}-original.svg`;
  const file = path.join(svgDir, `${id}.svg`);
  execFileSync("curl.exe", ["-fsSL", "-o", file, url]);
  let svg = fs.readFileSync(file, "utf8");
  if (!svg.includes("<svg")) throw new Error(`${id}: not an SVG`);
  let entry;
  if (col === "si") {
    const icon = si.find(i => i.slug === name);
    // Simple Icons are one-colour shapes; the brand colour comes with them in the catalogue
    svg = svg.replace("<svg ", `<svg fill="#${icon.hex}" `);
    entry = { id, title: icon.title, collection: "Simple Icons", version: SI_VER, license: "CC0-1.0", name, url,
      page: `https://simpleicons.org/?q=${encodeURIComponent(name)}`, source: icon.source, hex: icon.hex };
  } else {
    entry = { id, title: name, collection: "Devicon", version: DEV_VER, license: "MIT", name, url,
      page: `https://devicon.dev/` };
  }
  fs.writeFileSync(path.join(workDir, "render", `${id}.svg`), svg);
  fs.writeFileSync(path.join(workDir, "render", `${id}.html`),
    `<!doctype html><html><head><style>html,body{margin:0;padding:0;background:transparent;overflow:hidden}` +
    `img{display:block;width:128px;height:128px;object-fit:contain}</style></head>` +
    `<body><img src="${id}.svg"></body></html>`);
  out.push(entry);
  console.log(id.padEnd(14), col, name);
}
fs.writeFileSync(path.join(workDir, "logos.json"), JSON.stringify(out, null, 2));
