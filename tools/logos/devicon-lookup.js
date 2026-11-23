// Lists the Devicon entries matching the databases Simple Icons doesn't have.
// usage: node devicon-lookup.js <devicon.json>
const fs = require("fs");
const icons = JSON.parse(fs.readFileSync(process.argv[2], "utf8").replace(/^﻿/, ""));
const want = ["sqlserver","microsoftsql","oracle","db2","ibm","greenplum","firebird","redshift","aurora","rds","amazon","aws","yugabyte","citus","questdb","materialize","risingwave","percona","starrocks","manticore","azure","sqldatabase","cosmos","documentdb","csv"];
for (const q of want) {
  const hits = icons.filter(i => i.name.toLowerCase().includes(q) || (i.altnames || []).some(a => a.toLowerCase().includes(q)));
  console.log(q.padEnd(14), hits.slice(0, 5).map(i => `${i.name}{${(i.versions.svg || []).join(",")}}`).join("  "));
}
