// Writes THIRD-PARTY.md from logos.json (made by fetch.js).
// usage: node third-party.js <logos.json> <THIRD-PARTY.md>
const fs = require("fs");
const [input, output] = process.argv.slice(2);
const logos = JSON.parse(fs.readFileSync(input, "utf8"));
const drivers = {
  sqlite: "SQLite", postgres: "PostgreSQL", mysql: "MySQL", mariadb: "MariaDB", mongodb: "MongoDB", sqlserver: "SQL Server",
  timescale: "TimescaleDB", cockroach: "CockroachDB", tidb: "TiDB", oracle: "Oracle", duckdb: "DuckDB", snowflake: "Snowflake",
  redis: "Redis", cassandra: "Cassandra", elastic: "Elasticsearch", h2: "H2", firebird: "Firebird", yugabyte: "YugabyteDB",
  neon: "Neon", supabase: "Supabase", cratedb: "CrateDB", planetscale: "PlanetScale", singlestore: "SingleStore",
  doris: "Apache Doris", oceanbase: "OceanBase", "clickhouse-my": "ClickHouse", azuresql: "Azure SQL Database",
  cosmos: "Azure Cosmos DB", ferretdb: "FerretDB",
};
let md = `# Componenti di terze parti

## Loghi dei database (Simple Icons, Devicon)

I loghi dei database appartengono ai rispettivi proprietari e sono usati solo per indicare i
database supportati da Dbnova. Non implicano alcuna approvazione o affiliazione.

I file non sono stati ridisegnati: sono gli SVG delle due raccolte qui sotto, non modificati
(in \`assets/logos/svg/\`), convertiti in PNG da 128 px (\`assets/logos/*.png\`) e incorporati nel
programma. Per Simple Icons, che distribuisce forme a un solo colore, è applicato il colore del
marchio indicato dalla raccolta stessa.

| Raccolta | Versione | Licenza | Sito |
|---|---|---|---|
| Simple Icons | 16.38.0 | CC0 1.0 Universal (pubblico dominio) | https://simpleicons.org — https://github.com/simple-icons/simple-icons/blob/develop/LICENSE.md |
| Devicon | 2.18.0 | MIT | https://devicon.dev — https://github.com/devicons/devicon/blob/master/LICENSE |

| Database | Raccolta | Licenza | Icona | File scaricato |
|---|---|---|---|---|
`;
for (const l of [...logos].sort((a, b) => (drivers[a.id] || a.id).localeCompare(drivers[b.id] || b.id))) {
  const icon = l.collection === "Simple Icons" ? `${l.name} (colore #${l.hex})` : `${l.name}-original`;
  md += `| ${drivers[l.id] || l.id} | ${l.collection} ${l.version} | ${l.license} | ${icon} | ${l.url} |\n`;
}
md += `
I database senza un logo in queste raccolte (Amazon Redshift, Aurora, DocumentDB, IBM Db2,
Greenplum, Citus, QuestDB, Materialize, RisingWave, Percona, StarRocks, Manticore, File CSV)
mantengono il riquadro con la sigla, disegnato da Dbnova.

### Testo della licenza MIT (Devicon)

` + fs.readFileSync(process.argv[4], "utf8").trim().split(/\r?\n/).map(l => "    " + l).join("\n") + "\n";
// the other sections of the file (the Licenze window shows each "## " section on its own)
md += `
## DBeaver Community

Alcuni testi dell'interfaccia e impostazioni predefinite si ispirano a DBeaver Community
(https://github.com/dbeaver/dbeaver), distribuito con licenza Apache-2.0.
`;
fs.writeFileSync(output, md);
console.log(`${logos.length} loghi scritti in ${output}`);
