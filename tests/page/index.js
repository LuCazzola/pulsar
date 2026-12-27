// `node --test tests/page/` finds each *.test.mjs itself up to Node 20. Later versions start the folder, which is this
// file: a file that is not named here runs in no CI.
import('./media.test.mjs');
import('./page.test.mjs');
import('./app.test.mjs');
import('./app-screen.test.mjs');
import('./app-look.test.mjs');
import('./app-repositories.test.mjs');
