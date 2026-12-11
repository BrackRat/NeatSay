"""Surge XT layers: a performance played once on a Surge patch, kept beside the project as a take, and replayed.

A layer with source {"type": "surge", "patch": "factory/fx/fireworks", "notes": [[0, 72, 1.2, 100]]} is played by the Surge XT
that music-production's setup installs. Surge's oscillators, LFOs and noise run freely, so two renders of one note differ: the
rendering is a take, not a function of its inputs. So a take is recorded once, only when asked (`sfx.py render --record-takes`),
into the folder surge_takes beside the project file, and every later render plays that file. With its takes, a project renders
the same without Surge.

A take's key is the hash of what shapes the performance (the patch, the notes in time order, the controls, and which performance it
is) and of nothing that happens to it afterwards, so a change of pitch, gain, filter or placement records nothing. Its audio is
stored under its own hash, and a receipt named by the key is the one step that commits it: a render stopped at any point leaves at
most an unused file. An operating-system lock keeps two renders from recording one key twice. surge_takes holds only takes, so
it can go wherever the project goes: what the host is given and writes (the job, a copy of the patch, the raw take) is in the
render's own folder, and emptied once the take is read.

Surge XT and pedalboard are GPL-3.0. Nothing here loads them: music-production's scripts/surge_host.py, a separate program, is
given a job file and writes a WAV (the repository's MUSIC_PRODUCTION_CONTRACT.md). No patch and no part of Surge ships with this
skill.

at_tempo and board_intact are copied from music-production 0.9.2, scripts/musiclib/surge.py:

    MIT License, Copyright (c) 2026 music-skill contributors; the full notice is in
    LICENSES/music-production-MIT.txt beside this skill."""
import base64
import csv
import hashlib
import json
import math
import os
import re
import struct
import subprocess
import sys
from pathlib import Path

import numpy as np

from . import mpbridge, wav
from .record import is_link
from .samples import _forms, _words, locked

RATE = 48000
PEAK = 0.5                     # a take is kept at this peak, as other recorded layers come before the layer's gain
FOLDER = 'surge_takes'         # beside the project file
WORK = 'surge_work'            # in the render's folder: the job, the patch and the raw take of the recording under way, emptied once read
SCHEMA = 'sfx-surge-take/1'
LEAD_S = 0.1                   # the host plays this long before the first event and trims it, as music-production's render does
CONTROL_STEP_S = 0.005         # a bend or the mod wheel moves in steps at most this far apart
DEFAULT_BPM = 120.0
DEFAULT_TAIL_S = 2.0
DEFAULT_BEND_RANGE = 2
HOST_TIMEOUT_S = 300
FRAMES_SLACK = 2               # the host's take may differ from the length asked by this many frames of rounding
NATIVE_TAG = re.compile(r'(?:\.cp|cpython-)(\d)(\d+)')   # the Python a compiled module of pedalboard was built for
SILENT = 1e-6
WAV_NAME = re.compile(r'^[0-9a-f]{64}\.wav$')
UNPLAYABLE = {'MPE': 'it is an MPE patch, made for a controller that sends each note its own expression',
              'silent on a plain note': 'it is silent on a plain note'}


class SurgeError(ValueError):
    """A Surge layer cannot be played: no take and no word to record one, a take that changed, or Surge itself."""


def _sha(data):
    return hashlib.sha256(data).hexdigest()


def _n(value):
    """A time or level as one canonical number: 1 and 1.0 are the same, and rounding noise of a microsecond is not a change."""
    v = round(float(value), 6)
    return int(v) if v == int(v) else v


def performance(source):
    """What shapes a take, in one canonical form: the patch, the notes, the controls and which performance this is. `slot` is the
    variant's own (sound/layer/variant) or a named take."""
    bend = [[_n(t), _n(s)] for t, s in source.get('bend', [])]
    return {'format': 1, 'patch': source['patch'],
            'notes': sorted([_n(t), int(pitch), _n(length), int(velocity)] for t, pitch, length, velocity in source['notes']),
            'macros': {str(k): _n(source['macros'][k]) for k in sorted(source.get('macros', {}), key=str)},
            'bend': bend, 'bend_range': int(source.get('bend_range', DEFAULT_BEND_RANGE)) if bend else DEFAULT_BEND_RANGE,
            'wheel': [[_n(t), _n(v)] for t, v in source.get('wheel', [])],
            'bpm': _n(source.get('bpm', DEFAULT_BPM)), 'tail': _n(source.get('tail', DEFAULT_TAIL_S)),
            'slot': source.get('slot') or f"take:{int(source.get('take', 1))}"}


def key_of(perf):
    return _sha(json.dumps(perf, sort_keys=True, separators=(',', ':')).encode('utf-8'))


def _played(perf):
    """(start, stop, written pitch, velocity) of each note as it sounds: a key struck again ends its earlier note, and a note of
    no length is not played."""
    keys = {}
    for t, pitch, length, velocity in sorted(perf['notes']):
        keys.setdefault(pitch, []).append([t, t + length, velocity])
    out = []
    for pitch, notes in keys.items():
        for note, following in zip(notes, notes[1:]):
            note[1] = min(note[1], following[0])
        out += [(start, stop, pitch, velocity) for start, stop, velocity in notes if stop > start]
    return out


def _note_end(perf):
    """When the last note that sounds is let go."""
    return max(stop for _, stop, _, _ in _played(perf))


def length_s(perf):
    """How long the take of this performance is: its last note let go and its tail."""
    return _note_end(perf) + perf['tail']


def expected_frames(perf):
    return int(round((LEAD_S + length_s(perf)) * RATE)) - int(round(LEAD_S * RATE))


def _curve(points, end):
    """(seconds, value) along a curve, at most CONTROL_STEP_S apart and at every point written, from 0 to its last point or `end`.
    Before its first point it holds that point's value."""
    times, values = [p[0] for p in points], [p[1] for p in points]
    last = min(times[-1], end)
    count = int(math.ceil(last / CONTROL_STEP_S - 1e-9))
    grid = np.linspace(0.0, last, count + 1) if count > 0 else np.zeros(1)
    at = np.unique(np.concatenate([grid, [t for t in times if 0 <= t <= last]]))
    return zip(at.tolist(), np.interp(at, times, values).tolist())


def midi_events(perf, transpose):
    """The performance as the host takes it: [hex MIDI, seconds], LEAD_S late. Each key is played at its written pitch plus the
    patch's `transpose`; a key struck again ends its earlier note; at one time controls come first, then note-offs, then note-ons."""
    rows = []
    for start, stop, pitch, velocity in _played(perf):
        key = pitch + transpose
        if not 0 <= key <= 127:
            raise SurgeError(f'written key {pitch} is played as {key}, outside MIDI')     # out_of_range refuses these first
        rows.append((round(start + LEAD_S, 6), 2, bytes([0x90, key, velocity])))
        rows.append((round(stop + LEAD_S, 6), 1, bytes([0x80, key, 64])))
    end = length_s(perf)
    if perf['bend']:
        last = None
        for t, semitones in _curve(perf['bend'], end):
            value = max(0, min(16383, int(round(8192 + 8192 * semitones / perf['bend_range']))))
            if value != last:
                rows.append((round(t + LEAD_S, 6), 0, bytes([0xE0, value & 0x7F, value >> 7])))
                last = value
    if perf['wheel']:
        last = None
        for t, level in _curve(perf['wheel'], end):
            value = max(0, min(127, int(round(level * 127))))
            if value != last:
                rows.append((round(t + LEAD_S, 6), 0, bytes([0xB0, 1, value])))
                last = value
    rows.sort(key=lambda row: (row[0], row[1]))         # by the time the host is given, so rounding cannot put an on before its off
    return [[data.hex(), t] for t, _, data in rows]


SYNCED_DELAY = re.compile(r'fx(\d+)_p[01]$')  # a Delay effect's (type 1) left and right times
SYNCED_RATE = re.compile(r'[ab]_lfo\d+_rate$')


def at_tempo(fxp, bpm):
    """The .fxp `fxp` with its tempo-synced Delay times and LFO rates turned into free-running values for `bpm`, and
    the names of the parameters changed."""
    size = struct.unpack('>I', fxp[56:60])[0]
    chunk = fxp[60:60 + size]
    if fxp[:4] != b'CcnK' or chunk[:4] != b'sub3':
        raise ValueError('not a Surge patch')
    xml_size = struct.unpack('<I', chunk[4:8])[0]
    xml = chunk[32:32 + xml_size].decode('latin-1')
    fx_types = {m.group(1): float(m.group(2)) for m in re.finditer(r'<fx(\d+)_type [^>]*?value="([-+\d.eE]+)"', xml)}
    changed = []

    def free(m):
        name, attrs = m.group(1), m.group(2)
        if 'temposync="1"' not in attrs:
            return m.group(0)
        delay = SYNCED_DELAY.match(name)
        if delay and fx_types.get(delay.group(1)) == 1:
            shift = math.log2(120 / bpm)
        elif SYNCED_RATE.match(name):
            shift = math.log2(bpm / 120)
        else:
            return m.group(0)
        value = float(re.search(r'value="([-+\d.eE]+)"', attrs).group(1))
        attrs = re.sub(r'value="[-+\d.eE]+"', f'value="{value + shift:.6f}"', attrs, count=1).replace('temposync="1"', 'temposync="0"')
        changed.append(name)
        return f'<{name} {attrs}/>'

    new = re.sub(r'<(\w+) ([^>]*?)/>', free, xml).encode('latin-1')
    chunk = chunk[:4] + struct.pack('<I', len(new)) + chunk[8:32] + new + chunk[32 + xml_size:]
    # Only the chunk size changes; Surge leaves the header's byteSize at 0, and so does this.
    return fxp[:56] + struct.pack('>I', len(chunk)) + chunk + fxp[60 + size:], changed


def board_intact(pylib, record_sha256=None):
    """Whether the installed pedalboard is the files pip installed: every file its RECORD lists has the SHA-256 and
    size given there (PEP 376 and the wheel format: RECORD is the installer's list of the files it wrote, with their
    hashes), and no code file is in the package that RECORD does not list. With `record_sha256` (bootstrap writes it),
    RECORD itself must be the one installed."""
    pylib = Path(pylib)
    records = sorted(pylib.glob('pedalboard-*.dist-info/RECORD'))
    if len(records) != 1:
        return False
    data = records[0].read_bytes()
    if record_sha256 and _sha(data) != record_sha256:
        return False
    listed = set()
    for row in csv.reader(data.decode('utf-8').splitlines()):
        if len(row) < 3 or not row[1]:
            continue  # RECORD lists itself (and .pyc files) without a hash
        name, (algo, _, digest) = row[0], row[1].partition('=')
        f = (pylib / name).resolve()
        if pylib.resolve() not in f.parents or algo != 'sha256' or not f.is_file() or str(f.stat().st_size) != row[2]:
            return False
        h = hashlib.sha256(f.read_bytes()).digest()
        if base64.urlsafe_b64encode(h).rstrip(b'=').decode() != digest:
            return False
        listed.add(f)
    code = ('.py', '.pyd', '.so', '.dll', '.dylib')
    return not any(f.suffix in code and f.resolve() not in listed for f in (pylib / 'pedalboard').rglob('*'))


def load_catalog(skill):
    """{patch id: what music-production's catalog says of it}: every patch Surge XT comes with, measured."""
    path = Path(skill) / 'references' / 'surge-catalog.json'
    try:
        presets = json.loads(path.read_text(encoding='utf-8'))['presets']
    except (OSError, ValueError, KeyError, TypeError):
        raise SurgeError(f'music-production ({_version(skill)}) has no Surge catalog this skill can read') from None
    if not isinstance(presets, dict):
        raise SurgeError(f'music-production ({_version(skill)}) has no Surge catalog this skill can read')
    return presets


def refused(entry):
    """Why a catalog patch cannot play a layer's notes, or None."""
    for flag, why in UNPLAYABLE.items():
        if flag in entry.get('flags', []):
            return why
    return None


def find(presets, words='', role=None, character=None, project=''):
    """The ids of the patches that can be played and hold every word (or a regular form of it, whole) in their id, name, category or
    designer, of `role`, whose measured character holds each of the comma-separated `character` words. Each project sees them in an order
    of its own, the same each time, so that two games do not start from the same patches."""
    wanted = [_forms(w) for w in _words(words)]
    traits = [t.strip().lower() for t in (character or '').split(',') if t.strip()]
    found = []
    for key, entry in presets.items():
        if refused(entry) or (role and entry.get('role') != role):
            continue
        if not all(t in str(entry.get('character', '')).lower() for t in traits):
            continue
        held = set(_words(' '.join((key.replace('/', ' '), str(entry.get('name', '')), str(entry.get('category', '')), str(entry.get('source', ''))))))
        if all(forms & held for forms in wanted):
            found.append(key)
    return sorted(found, key=lambda key: hashlib.sha256(f'{project}\0{key}'.encode('utf-8')).digest())


def _flags(entry):
    return [f for f in entry.get('flags', []) if f not in UNPLAYABLE]


def _macro_labels(entry):
    macros = entry.get('macros') or {}
    return [f"{k}: {v.get('label')}" for k, v in sorted(macros.items()) if isinstance(v, dict) and v.get('label')]


def summary(key, entry):
    """One line for a list of patches."""
    m = entry.get('measured') or {}
    numbers = [f'{m[k]:g} {unit}' if unit != 'Hz' else f'centroid {m[k]:.0f} Hz' for k, unit in (('centroid_hz', 'Hz'), ('attack_s', 's attack'), ('tail_s', 's tail'))
               if isinstance(m.get(k), (int, float))]
    extra = f" [{', '.join(_flags(entry))}]" if _flags(entry) else ''
    labels = f" macros {', '.join(_macro_labels(entry))}" if _macro_labels(entry) else ''
    return f"{key}: {entry.get('character') or 'not measured'}; {', '.join(numbers)}{extra}{labels}"


def describe(key, entry):
    """A patch in full: what it is, how it measured, and what its controls move."""
    lines = [f"{key}: {entry.get('name')}, category {entry.get('category')}, role {entry.get('role')}, by {entry.get('source')}",
             f"  its own stated licence: {entry.get('license') or 'none'} (the audio you make with Surge XT is yours; the patch file is not shipped)",
             f'  {summary(key, entry).split(": ", 1)[1]}']
    if entry.get('transpose'):
        lines.append(f"  built to sound an octave off: its keys are played {entry['transpose']:+d} semitones, which this skill does, so write the pitch you want to hear")
    if entry.get('wheel'):
        lines.append(f"  mod wheel (`wheel`): {', '.join(str(t) for t in entry['wheel'])}")
    for number, macro in sorted((entry.get('macros') or {}).items()):
        if isinstance(macro, dict):
            lines.append(f"  macro {number} ({macro.get('label') or 'no label'}): {', '.join(str(t) for t in macro.get('targets', []))}")
    return lines


def status(config, skill):
    """What `doctor` says of Surge XT, which only surge layers need."""
    if skill is None:
        return ("not found (only surge layers need it; music-production's setup installs it, and one installed as a plugin sits in a "
                "folder of its own: name it with --music-skill DIR)")
    if config is None:
        return 'give --config to check it (only surge layers need it)'
    if not config.get('surge') or not config.get('pedalboard') or not config['surge'].get('catalog'):
        return "not in this configuration (only surge layers need it; music-production's bootstrap.py installs it)"
    try:
        Provider(None, config, skill)._locate()
        presets = load_catalog(skill)
    except SurgeError as error:
        return str(error)
    patches = Path(config['surge']['catalog'])
    if not patches.is_dir():
        return "the patch folder this configuration names is missing: run music-production's bootstrap.py again"
    usable = [entry for entry in presets.values() if not refused(entry)]
    playable = sum(1 for entry in usable if (patches / entry['path']).is_file())         # a patch is read, and checked, when it records
    if not playable:
        return "none of its patches that can play a layer is in its patch folder: run music-production's bootstrap.py again"
    missing = len(usable) - playable
    gone = f"; {missing} {'is' if missing == 1 else 'are'} missing from its patch folder, which music-production's bootstrap.py brings back" if missing else ''
    return f'OK ({playable} of its {len(presets)} patches can play a layer; {len(presets) - len(usable)} are MPE or silent{gone})'


def _write(path, data):
    with open(path, 'wb') as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())


class Provider:
    """The takes of one project, in `folder`. A take is replayed from there with no Surge. With `record`, one that is missing is
    played by the Surge of the music-production configuration `config`. The effects of a layer are recorded in the same way by another
    program of music-production's (surgefx.Effects)."""

    ENTRY, SCRIPT, PLUGIN = 'surge', 'surge_host.py', 'Surge XT'       # the configuration's entry, the host, the plugin
    MISSING = "this music-production configuration has no Surge XT with its patches: music-production's bootstrap.py installs them"
    SINCE = ''

    def __init__(self, folder, config=None, music_skill=None, record=False, work=None):
        self.folder = Path(folder) if folder else None
        self.work = work                # where a recording's job, patch and raw take go: a render gives its own folder's WORK
        self.config = config
        self.music_skill = music_skill
        self.record = record
        self.done = {}
        self.used = {}
        self.recorded = 0
        self._set_up = None
        self._presets = None

    def _no_link(self, path):
        if is_link(path):
            raise SurgeError(f'{Path(path).name} in the project is a link, which a Surge take is never read or written through')

    def _receipt(self, key):
        if self.folder is None:
            raise SurgeError(f"a Surge layer's take lives in {FOLDER} beside the project file: render it with sfx.py render")
        self._no_link(self.folder)
        path = self.folder / f'{key}.json'
        if not os.path.lexists(path):
            return None
        self._no_link(path)
        try:
            data = json.loads(path.read_text(encoding='utf-8'))
        except (OSError, ValueError):
            data = None
        if not (isinstance(data, dict) and data.get('schema') == SCHEMA and data.get('key') == key and isinstance(data.get('wav'), str)
                and WAV_NAME.match(data['wav']) and data.get('wav_sha256') == data['wav'][:-4] and isinstance(data.get('patch'), dict)
                and isinstance(data['patch'].get('id'), str) and isinstance(data.get('made_with'), dict)):
            raise SurgeError(f'{path.name} in {FOLDER} is not a receipt this skill wrote: move it out of the folder')
        return data

    def _called(self, receipt):
        return receipt['patch']['id']

    def _missing(self, receipt):
        path = self.folder / receipt['wav']
        self._no_link(path)
        if not path.is_file():
            return SurgeError(f"the recording of take {receipt['key'][:12]} ({self._called(receipt)}) is missing from {FOLDER}: put it back, "
                              f"or move its receipt {receipt['key']}.json out of the folder and record the take again")
        return None

    def _read(self, receipt, perf):
        missing = self._missing(receipt)
        if missing:
            raise missing
        if receipt.get('performance') != perf:
            raise SurgeError(f"the receipt {receipt['key']}.json in {FOLDER} is not of the performance its name says: move it out of the folder")
        expected, path = expected_frames(perf), self.folder / receipt['wav']
        if abs(receipt.get('frames', -1) - expected) > FRAMES_SLACK or path.stat().st_size > 1024 + (expected + FRAMES_SLACK) * 6:
            raise SurgeError(f"the take {receipt['wav']} in {FOLDER} is not the {expected} frames its performance plays: move it and its receipt out of the folder")
        data = path.read_bytes()          # the bytes checked are the bytes decoded
        if _sha(data) != receipt['wav_sha256']:
            raise SurgeError(f"the recording of take {receipt['key'][:12]} ({receipt['patch']['id']}) has changed since it was recorded: put the "
                             f"original back, or move {receipt['wav']} and its receipt out of the folder and record the take again")
        x, info = wav.decode(data)
        if info['rate'] != RATE or info['channels'] != 2 or len(x) != receipt.get('frames'):
            raise SurgeError(f"the recording of take {receipt['key'][:12]} is not the 48 kHz stereo take of {receipt.get('frames')} frames its receipt names")
        return np.asarray(x, dtype=np.float64)

    def _skill(self):
        try:
            skill = mpbridge.find_music_skill(self.music_skill)
        except mpbridge.MusicSkillError as error:
            raise SurgeError(str(error)) from None
        if skill is None:
            raise SurgeError('recording a Surge take needs the music-production skill, which installs Surge XT; one installed as a plugin '
                             'sits in a folder of its own: name it with --music-skill DIR')
        return Path(skill).resolve()         # the host runs in its own folder, where a relative path would be read again

    def _locate(self):
        """(plugin, pedalboard folder, host, skill folder), each checked as music-production checks them before it plays a part."""
        if self._set_up:
            return self._set_up
        if self.config is None:
            raise SurgeError("recording a Surge take needs music-production's configuration: add --config")
        found, board = self.config.get(self.ENTRY), self.config.get('pedalboard')
        if not found or not board or (self.ENTRY == 'surge' and not found.get('catalog')):
            raise SurgeError(self.MISSING)
        skill = self._skill()
        host = skill / 'scripts' / self.SCRIPT
        if not host.is_file():
            raise SurgeError(f'this music-production ({_version(skill)}) has no scripts/{self.SCRIPT}{self.SINCE}')
        plugin, binary, pylib = Path(found['path']), Path(found.get('binary', found['path'])), Path(board['path'])
        same = lambda a, b: os.path.normcase(os.path.realpath(a)) == os.path.normcase(os.path.realpath(b))
        if not (same(binary, plugin) or any(same(plugin, up) for up in binary.parents)):
            raise SurgeError(f"the {self.PLUGIN} binary checked ({binary.name}) is not the plugin that would load ({plugin.name}): run music-production's bootstrap.py again")
        if not binary.is_file() or _sha(binary.read_bytes()) != found.get('sha256'):
            raise SurgeError(f"the {self.PLUGIN} plugin is missing or changed ({binary.name}): run music-production's bootstrap.py again")
        if not (pylib / 'pedalboard').is_dir() or not board_intact(pylib, board.get('record_sha256')):
            raise SurgeError("pedalboard is not the package music-production installed: run its bootstrap.py again")
        native = [f for f in pylib.iterdir() if f.name.startswith('pedalboard')] + list((pylib / 'pedalboard').rglob('*'))   # its wheel puts the
        built = sorted({(int(m.group(1)), int(m.group(2))) for f in native if f.suffix in ('.pyd', '.so')     # compiled part beside the package
                        for m in [NATIVE_TAG.search(f.name)] if m})
        if built and tuple(sys.version_info[:2]) not in built:
            wanted = ' or '.join(f'{a}.{b}' for a, b in built)
            raise SurgeError(f"the pedalboard music-production installed is built for Python {wanted}, and this is Python {sys.version_info[0]}.{sys.version_info[1]}: "
                             f'run sfx.py with that Python')
        self._set_up = plugin.resolve(), pylib.resolve(), host, skill
        return self._set_up

    def _playable(self, perf):
        """The catalog entry of the performance's patch, once every written key, moved by the patch's transposition, is a MIDI key."""
        entry = self._entry(perf['patch'])
        shift = int(entry.get('transpose', 0))
        outside = sorted({n[1] for n in perf['notes'] if not 0 <= n[1] + shift <= 127})
        if outside:
            raise SurgeError(f"patch '{perf['patch']}' plays each key {shift:+d} semitones, so written keys {', '.join(map(str, outside))} fall outside "
                             f"MIDI's 0 to 127: write them an octave {'lower' if shift > 0 else 'higher'}, or choose another patch")
        return entry

    def _entry(self, patch):
        if self._presets is None:
            self._presets = load_catalog(self._skill())
        found = self._presets.get(patch)
        if found is None:
            raise SurgeError(f"there is no patch '{patch}' in Surge's catalog (sfx.py surge --find WORDS lists them)")
        why = refused(found)
        if why:
            raise SurgeError(f"patch '{patch}' cannot be used: {why}")
        return found

    def check(self, source):
        """Before a render makes its folder: this layer's take is there, or may be recorded."""
        perf = performance(source)
        receipt = self._receipt(key_of(perf))
        if receipt is not None:
            missing = self._missing(receipt)
            if missing:
                raise missing
        elif not self.record:
            raise self._no_take(perf)
        else:
            self._locate()
            self._playable(perf)

    @staticmethod
    def _no_take(perf):
        return SurgeError(f"its Surge layer ({perf['patch']}) has no recorded take: render with --record-takes --config CONFIG to record one, or bring back the "
                          f"project's {FOLDER} folder")

    def render(self, source):
        """The layer's take as stereo frames (n x 2) at a peak of PEAK."""
        perf = performance(source)
        key = key_of(perf)
        if key in self.done:
            return self.done[key]
        receipt = self._receipt(key)
        if receipt is None:
            if not self.record:
                raise self._no_take(perf)
            receipt = self._record(perf, key)
        x = self._read(receipt, perf)
        self.done[key] = x
        self.used[key] = receipt
        return x

    def _record(self, perf, key):
        plugin, pylib, host, skill = self._locate()
        entry = self._playable(perf)
        if self.work is None:
            raise SurgeError('a Surge take is recorded by a render (sfx.py render --record-takes), which gives it a folder to work in')
        patch = Path(self.config['surge']['catalog']) / entry['path']
        blob = patch.read_bytes() if patch.is_file() else b''
        if len(blob) != entry['bytes'] or _sha(blob) != entry['sha256']:
            raise SurgeError(f"the patch file of '{perf['patch']}' is missing or changed: run music-production's bootstrap.py again")
        self._no_link(self.folder)
        self.folder.mkdir(parents=True, exist_ok=True)
        self._no_link(self.folder / '.lock')
        with locked(self.folder):
            found = self._receipt(key)             # another render may have recorded it while this one waited
            if found is not None:
                return found
            return self._play(perf, key, entry, blob, plugin, pylib, host, skill)

    def _play(self, perf, key, entry, blob, plugin, pylib, host, skill):
        work = Path(self.work).absolute()          # not resolved: a link on the way is refused, not followed
        self._no_link(work.parent)
        self._no_link(work)
        work.mkdir(parents=True, exist_ok=True)
        hidden = self.folder / '.gdignore'             # inside a Godot project the editor would import every file here
        if not os.path.lexists(hidden):
            with open(hidden, 'xb'):
                pass
        job_file, out, private = (work / n for n in ('job.json', 'take.wav', 'patch.fxp'))
        for path in (job_file, out, private):
            self._no_link(path)
        duration, trim = LEAD_S + length_s(perf), int(round(LEAD_S * RATE))
        try:
            _write(private, at_tempo(blob, perf['bpm'])[0])     # the bytes checked, tempo-synced parts set free: the host reads this copy
            _write(job_file, json.dumps({'plugin': str(plugin), 'pylib': str(pylib), 'patch': str(private), 'out': str(out), 'rate': RATE,
                                         'events': midi_events(perf, int(entry.get('transpose', 0))), 'duration': duration, 'trim': trim,
                                         'macros': perf['macros'], 'bend_range': perf['bend_range']}).encode('utf-8'))
            try:
                proc = subprocess.run([sys.executable, str(host), str(job_file)], cwd=str(host.parent), capture_output=True, text=True, encoding='utf-8',
                                      errors='replace', env=mpbridge.child_env(), timeout=HOST_TIMEOUT_S, stdin=subprocess.DEVNULL)
            except subprocess.TimeoutExpired:
                raise SurgeError(f"Surge XT did not finish '{perf['patch']}' in {HOST_TIMEOUT_S} s") from None
            if proc.returncode != 0:
                said = (proc.stdout + proc.stderr).strip()[-300:]
                if 'pedalboard' in said and re.search(r'ImportError|ModuleNotFoundError|DLL load failed', said):
                    raise SurgeError(f"this Python ({sys.version_info[0]}.{sys.version_info[1]}) cannot load the pedalboard music-production installed: "
                                     f'run its bootstrap.py with this Python. {said}')
                raise SurgeError(f"Surge XT failed to play '{perf['patch']}' (music-production {_version(skill)}): {said}")
            try:
                data, info = wav.read(out)
            except ValueError as error:
                text = 'audio that is not finite' if 'finite' in str(error).lower() else f'no usable audio ({error})'
                raise SurgeError(f"Surge XT gave {text} for '{perf['patch']}' (music-production {_version(skill)})") from None
        finally:
            for path in (job_file, out, private):      # what the host was given and wrote goes no further than this take
                if os.path.lexists(path) and not is_link(path):
                    _write(path, b'')
        x = np.asarray(data, dtype=np.float64)
        if info['rate'] != RATE or x.ndim != 2 or x.shape[1] != 2 or not len(x):
            raise SurgeError(f"Surge XT gave no 48 kHz stereo audio for '{perf['patch']}'")
        expected = expected_frames(perf)
        if abs(len(x) - expected) > FRAMES_SLACK:
            raise SurgeError(f"Surge XT gave {len(x)} frames for '{perf['patch']}' where {expected} were asked: the take is not kept")
        peak = float(np.max(np.abs(x)))
        if peak <= SILENT:
            raise SurgeError(f"this take of '{perf['patch']}' was silent: try other notes for this patch")
        encoded = wav.encode(x * (PEAK / peak), rate=RATE, bits=24, dither=False)
        digest = _sha(encoded)
        final = self.folder / f'{digest}.wav'
        self._no_link(final)
        if not os.path.lexists(final):
            self._publish(encoded, final)
        elif final.read_bytes() != encoded:
            raise SurgeError(f'{final.name} in {FOLDER} is named like this take but holds other audio: move it out of the folder and record again')
        receipt = {'schema': SCHEMA, 'key': key, 'performance': perf, 'wav': final.name, 'wav_sha256': digest, 'frames': int(len(x)),
                   'patch': {k: entry.get(k) for k in ('name', 'source', 'category', 'license', 'sha256', 'transpose')} | {'id': perf['patch']},
                   'made_with': {'surge': self.config['surge'].get('version'), 'plugin_sha256': self.config['surge'].get('sha256'),
                                 'pedalboard': self.config['pedalboard'].get('version'), 'host_sha256': _sha(host.read_bytes()),
                                 'music_production': _version(skill)}}
        self._publish((json.dumps(receipt, indent=1) + '\n').encode('utf-8'), self.folder / f'{key}.json')
        self.recorded += 1
        return receipt

    def _publish(self, data, final):
        """`data` written under a name this call alone creates beside `final`, then renamed to it: nothing already there is
        written over, and a reader sees the whole file or none."""
        for n in range(100):
            staged = final.with_name(f'.{final.name}.{n}.part')
            try:
                with open(staged, 'xb') as f:
                    f.write(data)
                    f.flush()
                    os.fsync(f.fileno())
            except FileExistsError:
                continue
            os.replace(staged, final)
            return
        raise SurgeError(f'{FOLDER} holds a hundred unfinished files named like {final.name}: move them out')

    def listing(self):
        """What the render played, for its record."""
        return [{'take': key, 'wav': r['wav'], 'wav_sha256': r['wav_sha256'], 'patch': r['patch'], 'made_with': r['made_with']}
                for key, r in sorted(self.used.items())]

    def size(self):
        """The bytes of the takes in the folder (no link is followed)."""
        if self.folder is None or is_link(self.folder) or not self.folder.is_dir():
            return 0
        return sum(p.stat().st_size for p in self.folder.iterdir() if not is_link(p) and p.is_file())


class Players:
    """What a render plays recorded layers with: music-production's banks (or None), the project's Surge takes and, where a layer
    has effects, its effect takes (surgefx.Effects)."""

    def __init__(self, banks, takes, fx=None):
        self.banks = banks
        self.takes = takes
        self.fx = fx

    def feeds(self, source, samples):
        """What goes into a layer's effects by content, or None where that take is not recorded yet."""
        kind = source.get('type')
        if kind == 'sample':
            if samples is None:
                raise ValueError('a sample layer plays a recording of a sound library: render with --samples LIBRARY (sfx.py samples)')
            return {'recording': samples.provenance(source['library'], source['file'])['sha256']}
        if kind == 'instrument':
            if self.banks is None:
                raise ValueError("an instrument layer plays on music-production's sample banks: render with its configuration (--config)")
            return {'instrument': {k: v for k, v in self.banks.identity(source).items() if k != 'fluidsynth_sha256'}}        # a take plays on as it was recorded, whichever FluidSynth is there
        if kind == 'surge':
            receipt = self.takes._receipt(key_of(performance(source)))
            return None if receipt is None else {'take': receipt['wav_sha256']}
        return {}

    def effects(self, layer, dry, seed, place, channels, samples):
        """The wet layer for `dry`, the layer's own signal at unit gain, played once through its effects (surgefx.py)."""
        source = layer['source']
        feeds = self.feeds(source, samples)
        credit = None
        if source.get('type') == 'sample':
            found = samples.provenance(source['library'], source['file'])
            credit = {k: found.get(k) for k in ('recording', 'author', 'page', 'licence', 'conditions') if found.get(k)}
        return self.fx.apply(layer, dry, channels, place, self.fx.key(layer, channels, seed, place, feeds), credit)

    def render(self, source):
        if source.get('type') == 'surge':
            return self.takes.render(source)
        if self.banks is None:
            raise ValueError("an instrument layer plays on music-production's sample banks: render with its configuration (--config)")
        return self.banks.render(source)


def _version(skill):
    """music-production's version, from its SKILL.md, for messages and receipts."""
    try:
        found = re.search(r'version:\s*"?([0-9][^"\s]*)', (Path(skill) / 'SKILL.md').read_text(encoding='utf-8'))
    except OSError:
        return 'unknown'
    return found.group(1) if found else 'unknown'
