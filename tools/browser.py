"""A tiny driver for Chrome over its debugging pipe, so that the tests need nothing but Python and Chrome."""
import base64, fcntl, glob, json, os, shutil, subprocess, tempfile, time


def find_chrome():
    found = glob.glob(os.path.expanduser('~/.cache/ms-playwright/chromium_headless_shell-*/*/chrome-headless-shell'))
    names = ['chromium', 'chromium-browser', 'google-chrome']
    return os.environ.get('CHROME') or next(iter(found), None) or next(filter(None, map(shutil.which, names)), None)


class Page:
    def __init__(self, width=1360, height=820, dark=False, mobile=False, language='en-US'):
        r1, w1 = os.pipe()
        r2, w2 = os.pipe()

        def pipes():  # Chrome reads from 3 and writes to 4
            a, b = fcntl.fcntl(r1, fcntl.F_DUPFD, 20), fcntl.fcntl(w2, fcntl.F_DUPFD, 20)
            os.dup2(a, 3)
            os.dup2(b, 4)
        self.profile = tempfile.mkdtemp()
        self.process = subprocess.Popen(
            [find_chrome(), '--headless', '--remote-debugging-pipe', '--no-sandbox', '--user-data-dir=' + self.profile, 'about:blank'],
            preexec_fn=pipes, close_fds=False, stderr=subprocess.DEVNULL)
        os.close(r1)
        os.close(w2)
        self.to, self.back, self.rest = w1, os.fdopen(r2, 'rb', 0), b''
        self.n, self.session, self.log = 0, None, []
        target = next(t for t in self('Target.getTargets')['targetInfos'] if t['type'] == 'page')
        self.session = self('Target.attachToTarget', targetId=target['targetId'], flatten=True)['sessionId']
        self('Page.enable')
        self('Runtime.enable')
        self('Emulation.setDeviceMetricsOverride', width=width, height=height, deviceScaleFactor=1, mobile=mobile)
        self('Emulation.setEmulatedMedia', features=[{'name': 'prefers-color-scheme', 'value': 'dark' if dark else 'light'}])
        self('Page.addScriptToEvaluateOnNewDocument', source=f"Object.defineProperty(navigator, 'language', {{get: () => '{language}'}})")

    def __call__(self, method, **params):
        self.n += 1
        n, message = self.n, {'id': self.n, 'method': method, 'params': params}
        if self.session:
            message['sessionId'] = self.session
        data = json.dumps(message).encode() + b'\0'
        while data:
            data = data[os.write(self.to, data):]
        while True:
            while b'\0' not in self.rest:
                part = self.back.read(1 << 20)
                if not part:
                    raise SystemExit('Chrome ended')
                self.rest += part
            line, self.rest = self.rest.split(b'\0', 1)
            m = json.loads(line)
            if m.get('method') == 'Runtime.exceptionThrown':
                self.log.append(m['params']['exceptionDetails'].get('exception', {}).get('description', '?'))
            if m.get('method') == 'Runtime.consoleAPICalled' and m['params']['type'] in ('error', 'warning', 'assert'):
                self.log.append(str([a.get('value') for a in m['params']['args']]))
            if m.get('id') == n:
                if 'error' in m:
                    raise RuntimeError(f"{method}: {m['error']}")
                return m['result']

    def js(self, code):
        r = self('Runtime.evaluate', expression=code, awaitPromise=True, returnByValue=True)
        if 'exceptionDetails' in r:
            raise RuntimeError(str(r['exceptionDetails'])[:600])
        return r['result'].get('value')

    def shot(self, file):
        with open(file, 'wb') as f:
            f.write(base64.b64decode(self('Page.captureScreenshot', format='png')['data']))

    def mouse(self, kind, x, y, button='left', mod=0, down=0):
        self('Input.dispatchMouseEvent', type=kind, x=x, y=y, button=button, buttons=down, clickCount=1, modifiers=mod)

    def drag(self, x, y, to_x, to_y, button='left', mod=0, steps=8):
        down = {'left': 1, 'right': 2}[button]
        self.mouse('mouseMoved', x, y, 'none')
        self.mouse('mousePressed', x, y, button, mod, down)
        for i in range(1, steps + 1):
            self.mouse('mouseMoved', x + (to_x - x) * i / steps, y + (to_y - y) * i / steps, button, mod, down)
        self.mouse('mouseReleased', to_x, to_y, button, mod)
        time.sleep(.08)

    def key(self, key, mod=0):
        """mod: 1 Alt, 2 Ctrl, 8 Shift"""
        for kind in ('keyDown', 'keyUp'):
            self('Input.dispatchKeyEvent', type=kind, key=key, modifiers=mod)
        time.sleep(.05)

    def close(self):
        self.process.terminate()
        self.process.wait()
        shutil.rmtree(self.profile, ignore_errors=True)
