#!/usr/bin/env python3
"""Clicks through the built page (dist/, or DIST=FOLDER) in a real browser. Usage: tools/ui_test.py [OUTPUT_DIR]
Saves pictures of the page and copied blueprints for tools/game_test.sh to OUTPUT_DIR."""
import base64, functools, http.server, json, os, sys, tempfile, threading, time, traceback, zlib
from concurrent.futures import ThreadPoolExecutor

from browser import Page, find_chrome

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp()
DIST = os.environ.get('DIST') or f'{ROOT}/dist'
CZECH = 'ěščřžýáíéúůťďňĚŠČŘŽÝÁÍÉÚŮ'
LETTERS = '#abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ'


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def decode(text):
    return json.loads(zlib.decompress(base64.b64decode(text[1:])))


def encode(plan):
    return '0' + base64.b64encode(zlib.compress(json.dumps(plan).encode())).decode()


class App(Page):
    """The page with helpers that work in terms of what the user sees."""

    def __init__(self, url, name, language='cs-CZ', **options):
        super().__init__(language=language, **options)
        self.url, self.name, self.results = url, name, []
        self.load()

    def load(self):
        self('Page.navigate', url=self.url)
        for _ in range(100):
            time.sleep(.1)
            if self.js("/[1-9]/.test(document.getElementById('count')?.textContent ?? '')"):
                break
        time.sleep(.5)
        self.js("""window.T='';navigator.clipboard.write=async i=>{window.T=await(await i[0].getType('text/plain')).text()};0""")

    def ok(self, what, passed):
        self.results.append((bool(passed), f'{self.name}: {what}'))

    def text(self, selector):
        return self.js(f"document.querySelector({json.dumps(selector)})?.textContent")

    def wait(self):
        """Until the numbers stop changing."""
        last = None
        for _ in range(60):
            time.sleep(.07)
            now = self.text('#count')
            if now == last:
                return
            last = now

    def count(self):
        self.wait()
        return int(''.join(c for c in self.text('#count').split(', ', 1)[1] if c.isdigit()))

    def at(self, selector):
        return self.js(f"(()=>{{const e=document.querySelector({json.dumps(selector)});e.scrollIntoView({{block:'nearest'}});const r=e.getBoundingClientRect();return[r.x+r.width/2,r.y+r.height/2]}})()")

    def click(self, selector):
        x, y = self.at(selector)
        self.drag(x, y, x, y, steps=1)
        self.wait()

    def button(self, text):
        """Presses a button of the panel."""
        found = self.js(f"(()=>{{const b=[...document.querySelectorAll('#panel button')].find(b=>b.textContent=={json.dumps(text)});b?.click();return!!b}})()")
        self.wait()
        return found

    def check(self, text):
        found = self.js(f"(()=>{{const b=[...document.querySelectorAll('#panel label.check')].find(b=>b.textContent.trim()=={json.dumps(text)});b?.querySelector('input').click();return!!b}})()")
        self.wait()
        return found

    def choose(self, label, text, n=0):
        """Chooses an option by its text or value."""
        done = self.js(f"""(()=>{{const s=document.querySelectorAll({json.dumps(label if label[0] in '.#' else f'[aria-label="{label}"]')})[{n}];
            const o=[...s?.options??[]].find(o=>o.textContent=={json.dumps(text)}||o.value=={json.dumps(text)});if(!o)return false;
            s.value=o.value;s.dispatchEvent(new Event('change',{{bubbles:true}}));return true}})()""")
        self.wait()
        return done

    def slide(self, label, value):
        self.js(f"""(()=>{{const r=document.querySelector('input[type=range][aria-label="{label}"]');r.value={value};
            for(const e of['input','change'])r.dispatchEvent(new Event(e,{{bubbles:true}}))}})()""")
        self.wait()

    def plan(self):
        self.js("window.T='';document.getElementById('copy').click()")
        for _ in range(60):
            time.sleep(.05)
            if self.js('T'):
                self.last = decode(self.js('T'))
                return self.last
        raise RuntimeError('nothing was copied')

    def used(self):
        names = {}
        for t in self.plan()['blueprint'].get('tiles', []):
            names[t['name']] = names.get(t['name'], 0) + 1
        return names

    def open(self, data, name, wait=.8):
        b = base64.b64encode(data).decode()
        self.js(f"""(()=>{{const b=Uint8Array.from(atob('{b}'),c=>c.charCodeAt(0)),d=new DataTransfer(),i=document.getElementById('file');
            d.items.add(new File([b],'{name}'));i.files=d.files;i.dispatchEvent(new Event('change',{{bubbles:true}}))}})()""")
        time.sleep(wait)
        self.wait()

    def paste(self, text):
        self.js(f"""(()=>{{const d=new DataTransfer();d.setData('text/plain',{json.dumps(text)});
            window.dispatchEvent(new ClipboardEvent('paste',{{clipboardData:d}}))}})()""")
        time.sleep(.5)
        self.wait()

    def message(self):
        return self.js("document.getElementById('message').hidden?'':document.getElementById('message').textContent")

    def catch_downloads(self):
        """Files that the page saves are read here instead."""
        self.js("""window.F=null;HTMLAnchorElement.prototype.click=async function(){const t=await(await fetch(this.href)).text();window.F=[this.download,t]};0""")

    def saved(self, button):
        self.js('window.F=null')
        self.button(button)
        for _ in range(60):
            time.sleep(.05)
            if self.js('!!F'):
                return self.js('F')
        raise RuntimeError('nothing was saved')

    def foreign(self):
        """Czech texts on the page."""
        return set(self.js(f"""(()=>{{const bad=new Set(),cz=/[{CZECH}]/;for(const e of document.querySelectorAll('body *')){{
            if(['SCRIPT','STYLE'].includes(e.tagName))continue;for(const n of e.childNodes)if(n.nodeType==3&&cz.test(n.data))bad.add(n.data);
            for(const k of['title','ariaLabel','placeholder'])if(e[k]&&cz.test(e[k]))bad.add(e[k])}}bad.delete('Česky');bad.delete('Čeština');return[...bad]}})()"""))

    def picture(self, name):
        self.shot(f'{OUT}/{name}.png')

    def for_game(self, name):
        """Saves the copied blueprint with what should lie on the ground, for tools/game_test.sh."""
        tiles = self.plan()['blueprint']['tiles']
        names = sorted({t['name'] for t in tiles})
        w, h = (max(t['position'][k] for t in tiles) + 1 for k in 'xy')
        rows = [['.'] * w for _ in range(h)]
        for t in tiles:
            rows[t['position']['y']][t['position']['x']] = LETTERS[names.index(t['name'])]
        os.makedirs(f'{OUT}/game', exist_ok=True)
        with open(f'{OUT}/game/{name}.txt', 'w') as f:
            f.write(self.js('T'))
        with open(f'{OUT}/game/{name}.rows', 'w') as f:
            f.write(','.join(names) + '\n' + '\n'.join(map(''.join, rows)) + '\n')


def example(name):
    with open(f'{ROOT}/examples/{name}', 'rb') as f:
        return f.read()


def drawing(url):
    p = App(url, 'drawing')
    start = p.count()
    p.ok('names of presets fit on two lines', p.js("document.getElementById('presets').offsetHeight") <= 128)
    p.ok('the copied blueprint has all tiles', sum(p.used().values()) == start)
    p.for_game('drawing')
    p('Browser.grantPermissions', permissions=['clipboardReadWrite', 'clipboardSanitizedWrite'])
    p.js('delete navigator.clipboard.write')
    p.click('#copy')
    time.sleep(.5)
    p.ok('the real clipboard has it', decode(p.js('navigator.clipboard.readText()')) == p.last)
    p.load()
    p.drag(800, 200, 900, 240)
    one = p.count()
    p.ok(f'the pencil adds tiles ({start} to {one})', one > start)
    p.key('y')
    p.drag(800, 220, 850, 220)
    two = p.count()
    p.ok('mirrored drawing adds pairs', two > one and (two - one) % 2 == 0)
    p.key('y')
    p.key('z', 2)
    p.key('z', 2)
    p.ok('undo', p.count() == start)
    p.key('y', 2)
    p.ok('redo', p.count() == one)
    p.drag(300, 350, 400, 350, button='right')
    erased = p.count()
    p.ok('the right button erases', erased < one)
    p.key('u')
    p.drag(300, 350, 400, 350)
    p.ok('restore brings the picture back', p.count() == one)
    p.key('o')
    p.drag(600, 190, 700, 240)
    p.key('r')
    p.drag(760, 500, 860, 550, mod=8)
    shapes = p.count()
    p.ok('shapes', shapes > one + 50)
    p.key('g')
    p.drag(650, 215, 650, 215, steps=1)
    filled = p.count()
    p.ok('fill', filled > shapes)
    p.key('m')
    p.drag(560, 180, 720, 250)
    p.ok('the selection shows its buttons', p.js("!document.getElementById('selbar').hidden"))
    p.picture('drawing')
    before = p.count()
    p.drag(640, 215, 640, 300)
    p.ok('the selection moves', abs(p.count() - before) < before * .2 and p.js("!document.getElementById('selbar').hidden"))
    p.js("[...document.querySelectorAll('#selbar button')].find(b=>b.textContent=='Otočit').click()")
    p.ok('the selection turns', p.count() > 0)
    p.key('Delete')
    p.ok('Delete clears the selection', p.count() < before)
    p.key('Escape')
    x, y = p.at('input[type=range][aria-label="Šířka"]')
    size = p.text('#count').split(',')[0]
    p.drag(x - 8, y, x + 30, y, steps=12)
    p.wait()
    p.ok('the width slider', p.text('#count').split(',')[0] != size)
    p.click('#presets [data-id=ship]')
    p.ok('a preset keeps the drawing', p.js("!document.getElementById('discard').hidden && !!document.querySelector('#presets [data-id=ship][aria-pressed=true]')"))
    p.click('#discard')
    p.ok('drawing discarded', p.js("document.getElementById('discard').hidden"))
    p.key('z', 2)
    p.ok('and brought back', p.js("!document.getElementById('discard').hidden"))
    p.choose('Rozdělit', 'Kniha, díly 64 × 64')
    p.ok('a book', len(p.plan()['blueprint_book']['blueprints']) > 1)
    p.choose('Rozdělit', 'Jeden plán')
    p.button('Uložit nastavení jako předvolbu')
    p.js("document.querySelector('#presets .own').click()")
    p.ok('own preset', p.js("document.querySelector('#presets button').dataset.id") == 'own-1')
    p.click('#blank')
    p.key('b')
    p.drag(300, 300, 600, 300)
    p.ok('blank canvas', p.count() > 10)
    return p


def colors(url):
    p = App(url, 'colors')
    chip = lambda name: (p.js(f"document.querySelector('#panel .chip[data-name=\"{name}\"]').click()"), p.wait())
    value = lambda i: p.js(f"document.querySelectorAll('.color select')[{i}].value")
    ink = lambda: p.js("document.getElementById('ink').dataset.name ?? document.getElementById('ink').ariaLabel")
    opened = lambda: p.js("document.getElementById('inks').matches(':popover-open')")

    def pick(name):
        p.click('#ink')
        if name == 'concrete-blue':
            p.picture('inks')
        p.click(f'#inks [data-name={name}]')
        p.ok(f'{name} chosen on the left', not opened())

    p.ok('no swatch with one tile', p.js("document.getElementById('ink').hidden"))
    p.ok('several colors', p.button('Více barev'))
    used = p.used()
    p.ok(f'uses several tiles ({len(used)})', len(used) > 1)
    p.picture('colors')
    top = max(used, key=used.get)
    chip(top)
    less = p.used()
    p.ok('a forbidden tile is not used', top not in less and sum(less.values()) == sum(used.values()))
    chip(top)
    p.ok('allowed again', p.used() == used)
    p.js("document.querySelectorAll('.family').forEach(b=>b.click())")
    p.ok('the last tile stays', p.js("document.querySelectorAll('#panel .chip[aria-pressed=true]').length") >= 1 and 'Aspoň' in p.message())
    while p.js("document.querySelectorAll('#panel .chip[aria-pressed=false]').length"):
        p.key('z', 2)
        p.wait()
    p.ok('Color Coding tiles', p.check('Mám mod Color Coding') and p.js("document.querySelectorAll('#panel .palette .chip').length") > 36)
    p.choose('.color select', 'concrete-red')
    used = p.used()
    p.ok('manual color', used.get('concrete-red', 0) > 300 and value(0) == 'concrete-red')
    p.choose('.color select', 'empty', 1)
    p.ok('a color left empty', sum(p.used().values()) < sum(used.values()) and value(1) == 'empty')
    chip('concrete-red')
    p.ok('a forbidden manual tile is replaced', 'concrete-red' not in p.used())
    chip('concrete-red')
    p.ok('and comes back', p.used().get('concrete-red', 0) > 300)
    p.slide('Počet barev', 4)
    p.ok('manual color stays with fewer colors', p.js("document.querySelectorAll('.color').length") <= 4 and p.used().get('concrete-red', 0) > 300)
    p.ok('back to automatic', p.button('Zpět na automatické') and p.js("document.querySelectorAll('.color.set').length") == 0 and 'concrete-red' not in p.used())
    pick('concrete-blue')
    before = p.used().get('concrete-blue', 0)
    p.drag(500, 190, 700, 200)
    after = p.used().get('concrete-blue', 0)
    p.ok(f'drawing in blue ({before} to {after})', after > before + 15)
    p.for_game('colors')
    p.key('z', 2)
    p.ok('undo keeps the chosen tile', 'modr' in p.js("document.getElementById('ink').ariaLabel").lower())
    p.key('y', 2)
    pick('concrete')
    p.drag(600, 195, 600, 195, steps=1, mod=1)
    p.ok('a tile picked up with Alt', 'modr' in p.js("document.getElementById('ink').ariaLabel").lower())
    p.choose('Sada dlaždic', 'k2')
    p.ok('the drawing keeps its tile in another set', p.used().get('concrete-blue', 0) >= after - 5)
    p.ok('K2 plates offered', p.text('#panel .palette').count('Pláty K2') == 1)
    p.button('Jedna dlaždice')
    p.ok('back to one tile', len(p.used()) == 1)
    return p


def saving(url):
    p = App(url, 'files')
    p.catch_downloads()
    p.open(example('ship-tiles.png'), 'my ship.png')
    p.drag(500, 300, 700, 320)
    p.button('Světlá místa')
    p.slide('Šířka', 90)
    state = p.text('#count'), p.used()
    name, project = p.saved('Uložit projekt')
    p.ok('the project is named after the picture', name == 'my ship.tileart.json')
    p.ok('the blueprint in a file', decode(p.saved('Uložit plán')[1]) == p.plan())
    time.sleep(1)
    p.load()
    p.catch_downloads()
    p.ok(f'the page continues after closing', (p.text('#count'), p.used()) == state)
    p.click('#blank')
    p.open(project.encode(), 'x.json')
    p.ok('the project opens', (p.text('#count'), p.used()) == state and p.text('#name') == 'my ship.png')
    p.ok('its drawing can be discarded', p.js("!document.getElementById('discard').hidden"))
    p.open(b'{"app":"factorio-tile-art","version":1}', 'bad.json')
    p.ok('a damaged project is refused', 'nejde otevřít' in p.message())
    p.open(b'hello', 'x.png')
    p.ok('not a picture', 'neumím otevřít' in p.message())

    plan = p.plan()
    p.paste(encode(plan))
    p.ok('own blueprint pasted back', p.used() == state[1])
    p.choose('Rozdělit', 'Kniha, díly 32 × 32')
    book = p.plan()
    p.paste(encode(book))
    p.choose('Rozdělit', 'Jeden plán')
    p.ok('own book pasted back', p.used() == state[1])
    tiles = [{'name': n, 'position': {'x': x, 'y': 0}} for x, n in enumerate(['my-red-floor', 'concrete', 'my-red-floor'])]
    plan = {'blueprint': {'item': 'blueprint', 'version': 2 << 48, 'tiles': tiles, 'entities': [{'entity_number': 1, 'name': 'pipe', 'position': {'x': .5, 'y': .5}}]}}
    p.paste(encode(plan))
    p.ok('tiles of an unknown mod', p.used() == {'my-red-floor': 2, 'concrete': 1} and 'budovy' in p.message())
    p.paste('0hello')
    p.ok('not a blueprint', 'není plán' in p.message())

    tile = lambda **more: {'type': 'tile', 'map_color': {'r': .2, 'g': .5, 'b': .3}, 'minable': {'mining_time': .1, 'result': more['name']}, **more}
    item = lambda name: {'type': 'item', 'name': name, 'place_as_tile': {'result': name, 'condition_size': 1, 'condition': {'layers': {'water_tile': True}}}}
    dump = {'tile': {n: tile(name=n) for n in ('concrete', 'moss-floor')}, 'item': {n: item(n) for n in ('concrete', 'moss-floor')}}
    p.open(json.dumps(dump).encode(), 'data-raw-dump.json')
    p.button('Jedna dlaždice')
    options = p.js("[...document.querySelectorAll('#tile option')].map(o=>o.textContent)")
    p.ok(f'tiles of the own game {options}', p.js("document.querySelector('#set').selectedOptions[0].textContent") == 'Moje hra' and 'Moss floor' in options)
    p.load()
    p.ok('own sets stay', p.js("[...document.querySelector('#set').options].some(o=>o.textContent=='Moje hra')"))
    return p


def language(url):
    p = App(url, 'language', language='en-US')
    p.ok('an English browser gets English', p.js('document.documentElement.lang') == 'en')
    bad, missing = p.foreign(), []

    def seen(what, found):
        bad.update(p.foreign())
        if not found:
            missing.append(what)
    for t in ['Dark parts', 'Manual', 'Automatic', 'Local', 'Color', 'Keep', 'Remove', 'Top, bottom', 'Left, right', 'Silhouette', 'Light parts', 'Several colors', 'One tile']:
        seen(t, p.button(t))
    p.button('Light parts')
    for label, t in [('Method', 'Atkinson'), ('Method', 'Noise'), ('Split', 'Book, parts of 64 × 64'), ('Ground', 'Space'), ('Ground', 'Grass'), ('Tile set', 'space-age'), ('Tile set', 'k2-space-age'), ('Tile set', 'base')]:
        seen(t, p.choose(label, t))
    p.ok(f'all controls {missing}', not missing)
    p.ok(f'nothing left in Czech {bad}', not bad)
    p.picture('english')
    p.drag(500, 190, 700, 560)
    p.click('#speak')
    p.ok('Czech keeps the drawing', p.js("!document.getElementById('discard').hidden") and p.text('#copy') == 'Zkopírovat plán' and 'dlaždic' in p.text('#count'))
    p.load()
    p.ok('the language is remembered', p.js('document.documentElement.lang') == 'cs')
    return p


def phone(url):
    p = App(url, 'phone', width=390, height=844, mobile=True)
    p.ok('nothing is wider than the screen', p.js('document.documentElement.scrollWidth') <= 390)
    p.button('Více barev')
    p.click('#ink')
    p.ok('tiles to draw with fit', p.js("(()=>{const r=document.getElementById('inks').getBoundingClientRect();return r.left>=0&&r.right<=innerWidth&&r.top>=0&&r.height>40})()"))
    p.picture('phone')
    return p


def limited(url):
    """A browser that starts no worker and refuses the modern way of copying."""
    p = App(url, 'limited')
    p('Page.addScriptToEvaluateOnNewDocument', source="""const W=Worker;self.Worker=class extends W{constructor(){super(URL.createObjectURL(new Blob(['throw 1'])))}}""")
    p.load()
    start = p.count()
    p.button('Silueta')
    p.ok('converts without a worker', p.count() != start)
    p.js("window.T='';navigator.clipboard.write=async()=>{throw 1};navigator.clipboard.writeText=async t=>{window.T=t}")
    p.ok('copies the older way', sum(p.used().values()) == p.count())
    p.log = [e for e in p.log if 'Uncaught' not in e and e != '?']
    return p


def offline(_):
    """Without the internet: the page comes from its own server, which goes away."""
    own = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(Quiet, directory=DIST))
    threading.Thread(target=own.serve_forever, daemon=True).start()
    p = App(f'http://127.0.0.1:{own.server_port}/', 'offline')
    saved = p.js("navigator.serviceWorker.ready.then(()=>new Promise(r=>setTimeout(r,500))).then(()=>caches.open('tile-art-page')).then(c=>c.keys()).then(k=>k.length)")
    own.shutdown()
    own.server_close()
    p.load()
    p.ok(f'the page works without the internet ({saved} files)', p.count() > 0 and p.button('Více barev') and p.plan())
    p.log = [e for e in p.log if 'ERR_CONNECTION' not in e]
    return p


def dark(url):
    p = App(url, 'speed', dark=True)
    p.picture('dark')
    time.sleep(.5)
    median = """(async()=>{const r=document.querySelector('input[type=range][aria-label="%s"]'),c=document.getElementById('count'),t=[];
        for(let i=0;i<15;i++){const a=performance.now(),was=c.textContent;r.value=%s+i;r.dispatchEvent(new Event('input',{bubbles:true}));
        while(c.textContent==was&&performance.now()-a<1000)await new Promise(q=>requestAnimationFrame(q));t.push(performance.now()-a)}
        return t.sort((a,b)=>a-b)[7]})()"""
    small, large = p.js(median % ('Šířka', 150)), p.js(median % ('Šířka', 580))
    p.ok(f'slider to screen: {small:.0f} ms at 150 tiles, {large:.0f} ms at 580', small < 100)
    return p


def run(part, url):
    p = None
    try:
        p = part(url)
        p.ok(f'no errors {p.log[:3]}', not p.log)
        p.close()
        return p.results
    except Exception:
        return [(False, f'{part.__name__}: {traceback.format_exc()}')]


if not find_chrome():
    print('No Chrome, the page was not tested. Set CHROME to its path.')
    sys.exit(0)
os.makedirs(OUT, exist_ok=True)
server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), functools.partial(Quiet, directory=DIST))
threading.Thread(target=server.serve_forever, daemon=True).start()
address = f'http://127.0.0.1:{server.server_port}/'
with ThreadPoolExecutor(3) as pool:
    # the speed is measured alone at the end
    results = sum(pool.map(lambda part: run(part, address), [drawing, colors, saving, language, phone, limited, offline]), [])
results += run(dark, address)
failed = [text for passed, text in results if not passed]
print('\n'.join('FAILED ' + t for t in failed) or 'no failures')
print(f'{len(results) - len(failed)} of {len(results)} checks of the page passed;', results[-2][1])
print('pictures and blueprints:', OUT)
sys.exit(bool(failed))
