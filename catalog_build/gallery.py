"""The banner and the pictures of Nexus mod pages, which its API doesn't give and which answer 403 to
anything but a browser: read in a background tab of the one listening on localhost:9222."""
import asyncio, json, urllib.request
import websockets

BROWSER = "http://127.0.0.1:9222"
PAUSE = 4  # seconds between the pages
# Only the page's own pictures: users' ones and other mods' lie in other dirs.
LINKS = """[...document.querySelectorAll('a[href*="/images/%d/"]')].map(a => a.href)"""
BANNER = r"""(document.documentElement.outerHTML.match(
    /https:[^"'() ]*\/images\/headers\/%d_[^"'() ?]*/) || [""])[0]"""


def ask(path):
    return json.load(urllib.request.urlopen(BROWSER + path, timeout=10))


async def call(ws, method, **params):
    await ws.send(json.dumps({"id": 1, "method": method, "params": params}))
    while (msg := json.loads(await ws.recv())).get("id") != 1:
        pass
    return msg.get("result", {})


async def evaluate(ws, js):
    return (await call(ws, "Runtime.evaluate", expression=js, returnByValue=True)
            ).get("result", {}).get("value")


async def read_page(ws, page):
    """{"banner": URL or "", "pictures": URLs} of the page, None if it didn't load."""
    url = f"https://www.nexusmods.com/battlebrothers/mods/{page}?tab=images"
    await call(ws, "Page.navigate", url=url)
    for _ in range(20):
        await asyncio.sleep(1)
        if await evaluate(ws, "location.href.includes('/mods/%d') && document.readyState" % page) \
                == "complete":
            break
    else:
        return None
    await asyncio.sleep(1)  # the tab's content comes after the page's
    if "Nexus" not in (await evaluate(ws, "document.title") or ""):
        return None
    return {"banner": await evaluate(ws, BANNER % page),
            "pictures": list(dict.fromkeys(await evaluate(ws, LINKS % page)))}


async def read(pages, keep):
    async with websockets.connect(ask("/json/version")["webSocketDebuggerUrl"]) as browser:
        tab = (await call(browser, "Target.createTarget", url="about:blank",
                          background=True))["targetId"]
    try:
        ws_url = next(t["webSocketDebuggerUrl"] for t in ask("/json/list") if t["id"] == tab)
        async with websockets.connect(ws_url, max_size=None) as ws:
            for page in pages:
                keep(page, await read_page(ws, page))
                await asyncio.sleep(PAUSE)
    finally:
        urllib.request.urlopen(f"{BROWSER}/json/close/{tab}")


def fetch(pages, keep):
    """Calls keep(page, what read_page gives) for every page."""
    asyncio.run(read(pages, keep))
