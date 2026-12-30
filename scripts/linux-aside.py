"""« Click the wallpaper to see the desktop » on a real Linux desktop (X11): windows and desktop icons turn to the sides
and come back, an icon does nothing, a new window and Zima being killed bring things back.
Needs a session with effects on and icons, Zima started in it with ZIMA_PROBE_DESK=1, and python3-xlib, xterm, imagemagick.
Usage: python3 scripts/linux-aside.py <zima binary> <pictures folder> [wallpaper x,y] [an icon's x,y]"""
import base64, os, subprocess, sys, time
from Xlib import X, display
from Xlib.ext import xtest

exe, out = os.path.realpath(sys.argv[1]), sys.argv[2]
wall, icon = [tuple(map(int, (sys.argv[i] if len(sys.argv) > i else d).split(","))) for i, d in ((3, "450,40"), (4, "70,40"))]
os.makedirs(out, exist_ok=True)
d = display.Display()
root, atom = d.screen().root, d.intern_atom
fails = []


def prop(w, name):
    try:
        p = w.get_full_property(atom(name), X.AnyPropertyType)
        return list(p.value) if p else []
    except Exception:
        return []


def named(title):
    for i in prop(root, "_NET_CLIENT_LIST"):
        w = d.create_resource_object("window", i)
        try:
            if w.get_wm_name() == title:
                return w
        except Exception:
            pass


def hidden(w):
    return atom("_NET_WM_STATE_HIDDEN") in prop(w, "_NET_WM_STATE")


def kind(w):
    return (prop(w, "_NET_WM_WINDOW_TYPE") or [0])[0]


def children(w):
    try:
        return w.query_tree().children
    except Exception:
        return []


def edges():
    """What stands at the sides: (x, y, w, h), top to bottom."""
    found = []
    for w in children(root):
        try:
            a = w.get_attributes()
            if a.map_state == 2 and a.override_redirect and kind(w) == atom("_NET_WM_WINDOW_TYPE_DND"):
                g = w.get_geometry()
                found.append((g.x, g.y, g.width, g.height))
        except Exception:
            pass
    return sorted(found, key=lambda e: e[1])


def icons():
    """The desktop's icons can be seen: no window of Zima's covers them."""
    for top in children(root):
        for w in [top] + children(top):
            if kind(w) == atom("_NET_WM_WINDOW_TYPE_DESKTOP"):
                return not any(c.get_attributes().override_redirect and c.get_attributes().map_state == 2 for c in children(w))
    return False


def front():
    p = prop(root, "_NET_ACTIVE_WINDOW")
    try:
        return d.create_resource_object("window", p[0]).get_wm_name()
    except Exception:
        return None


def click(at):
    xtest.fake_input(d, X.MotionNotify, x=at[0], y=at[1])
    d.sync()
    time.sleep(0.12)
    xtest.fake_input(d, X.ButtonPress, 1)
    d.sync()
    time.sleep(0.05)
    xtest.fake_input(d, X.ButtonRelease, 1)
    d.sync()


def middle(e):
    return e[0] + e[2] // 2, e[1] + e[3] // 2


def state():
    return f"red hidden {hidden(red)}, green hidden {hidden(green)}, icons {icons()}, edges {edges()}, front {front()}"


def expect(what, test, shot=None):
    end = time.time() + 5
    while not test() and time.time() < end:
        time.sleep(0.1)
    ok = test()
    print(("ok    " if ok else "FAIL  ") + what + ("" if ok else ": " + state()), flush=True)
    if not ok:
        fails.append(what)
    time.sleep(0.7)
    if shot:
        subprocess.run(["import", "-window", "root", f"{out}/{shot}.png"])


def app(title, where, colour):
    return subprocess.Popen(["xterm", "-T", title, "-geometry", where, "-bg", colour, "-fg", "white", "-e", "sleep", "300"], stderr=subprocess.DEVNULL)


def wait_for(find):
    end = time.time() + 30
    while time.time() < end:
        found = find()
        if found:
            time.sleep(1.5)
            return found
        time.sleep(0.2)
    sys.exit("something the test needs never came up")


board = wait_for(lambda: named("Zima Widgets"))
apps = [app("red", "60x16+330+90", "darkred")]
red = wait_for(lambda: named("red"))
apps.append(app("green", "70x18+560+250", "darkgreen"))
green = wait_for(lambda: named("green"))
away = lambda: hidden(red) and hidden(green) and not icons() and len(edges()) == 3
back = lambda: not hidden(red) and not hidden(green) and icons() and not edges()
expect("nothing is aside at first", back, "0-before")
# A slow machine: the cards can be there before the rest of Zima has started.
for _ in range(8):
    click(wall)
    end = time.time() + 4
    while time.time() < end and not edges():
        time.sleep(0.2)
    if edges():
        break
expect("a click turns windows and icons aside", away, "1-aside")
width = d.screen().width_in_pixels
sides = [e[0] + e[2] < 220 for e in edges()]
if sides.count(True) != 1 or any(e[0] < 0 or e[0] + e[2] > width for e in edges()):
    fails.append(f"they stand in the wrong places: {edges()}")
click(wall)
expect("a click on the wallpaper brings all back", lambda: back() and front() == "green", "2-back")
click(wall)
expect("and turns them aside again", away)
for e in [e for e in edges() if e[0] + e[2] < 220]:
    click(middle(e))
expect("a click on the icons brings only them back", lambda: icons() and len(edges()) == 2 and hidden(red) and hidden(green), "3-icons")
for e in edges()[-1:]:
    click(middle(e))
expect("a click on a turned window brings it to the front", lambda: back() and front() == "red", "4-window")
click(icon)
time.sleep(1.2)
expect("a click on an icon turns nothing", back, "4b-icon")
time.sleep(0.4)
click(wall)
expect("aside once more", away)
apps.append(app("blue", "40x8+400+480", "navy"))
expect("a new window brings all back", back, "5-new-window")
apps.pop().kill()
time.sleep(0.8)
click(wall)
expect("aside before Zima is killed", away)
for p in filter(str.isdigit, os.listdir("/proc")):
    try:
        if os.path.realpath(f"/proc/{p}/exe") == exe and f"DISPLAY={os.environ['DISPLAY']}\0".encode() in open(f"/proc/{p}/environ", "rb").read():
            os.kill(int(p), 9)
    except OSError:
        pass
expect("Zima killed: the icons are there", lambda: icons() and not edges(), "6-killed")
for p in apps:
    p.kill()
if fails:
    # The log is all that is left of a test machine.
    for shot in ("0-before", "4-window", "4b-icon"):
        jpg = subprocess.run(["convert", f"{out}/{shot}.png", "-resize", "50%", "-quality", "55", "jpg:-"], capture_output=True).stdout
        print("PICTURE", shot, base64.b64encode(jpg).decode())
sys.exit("\n".join(["", *fails]) if fails else 0)
