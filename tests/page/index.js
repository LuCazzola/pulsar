// `node --test tests/page/` finds each *.test.mjs itself up to Node 20. Later versions start the folder, which is this file.
import('./media.test.mjs');
import('./page.test.mjs');
