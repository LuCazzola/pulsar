// `node --test tests/page/` finds each *.test.mjs itself up to Node 20. Later versions start the folder, which is this file.
import('./media.test.mjs');
import('./page.test.mjs');
// The layout and the keyboard of the screen Phones of the app, on each version of Node.
import('./app-screen.test.mjs');
import('./app-look.test.mjs');
