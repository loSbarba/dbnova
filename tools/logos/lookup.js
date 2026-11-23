// Lists the Simple Icons entries matching each database of the app.
// usage: node lookup.js <si-data.json>
const fs = require("fs");
const icons = JSON.parse(fs.readFileSync(process.argv[2], "utf8").replace(/^﻿/, ""));
const want = ["sqlite","postgresql","mysql","mariadb","mongodb","sql server","timescale","greenplum","cockroach","tidb","pingcap","oracle","db2","ibm","duckdb","snowflake","redis","cassandra","elasticsearch","h2","firebird","redshift","aurora","rds","yugabyte","neon","supabase","citus","questdb","crate","materialize","risingwave","percona","planetscale","singlestore","starrocks","doris","oceanbase","clickhouse","manticore","azure","documentdb","cosmos","ferret","amazon"];
for (const q of want) {
  const hits = icons.filter(i => i.title.toLowerCase().includes(q) || (i.slug || "").includes(q.replace(/ /g, "")));
  console.log(q.padEnd(14), hits.slice(0, 5).map(i => `${i.title}[${i.slug}|#${i.hex}]`).join("  "));
}
