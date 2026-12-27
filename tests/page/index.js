// For `node --test tests/page/` by hand: up to Node 20 it finds each *.test.mjs itself. Later versions start the folder,
// which is this file. It takes each file of the folder. The CI needs no list either: tests/contract/tests/page_live.rs
// starts each file by itself.
const {readdirSync} = require('node:fs');
for (const name of readdirSync(__dirname).filter(name => name.endsWith('.test.mjs')).sort()) import(`./${name}`);
