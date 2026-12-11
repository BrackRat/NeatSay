"""Surge XT effects on a layer: the layer played once through up to four of Surge XT's own effects, kept beside the project as a
take, and replayed.

A layer with "surge_fx": {"effects": [{"type": "ring_modulator", "params": {"carrier_frequency": 180}}], "tail": 1.0} goes through the
Surge XT Effects that music-production's setup installs (music-skill 0.11 or later), after its envelope and before its gain, and rings on for `tail`
seconds. As with a Surge layer's notes (surge.py), the result is a take: recorded once, only when asked (`sfx.py render --record-takes`), kept
in surge_takes beside the project, and played by every later render, which needs no Surge. A layer without its effect is another sound, so a
missing take stops the render.

A take's key is the hash of what shapes the sound that goes in and what is done to it: the effects as written, the tail, the layer as its variant
resolved it (without its place and gain, and the sound's own chain), what feeds it (a recording's hash, a Surge take's, an instrument's), and the seed
and the layer's place where the source uses them. It is looked up by that key alone, and its audio is a bounce: a later version of this skill plays it
as it was recorded.

Nothing here loads Surge XT Effects: music-production's scripts/surgefx_host.py (GPL-3.0-or-later), a separate program, is given a job file and raw
audio and writes raw audio and a report. The types, their controls and limits are read from its references/surge-fx.json.

host_chain, check_report, _shown and _through_host are adapted from music-production 0.11.0, scripts/musiclib/surgefx.py:

    MIT License, Copyright (c) 2026 music-skill contributors; the full notice is in
    LICENSES/music-production-MIT.txt beside this skill."""
import hashlib
import json
import math
import os
import re
import subprocess
import sys
from pathlib import Path

import numpy as np

from . import curves, mpbridge, surge, wav
from .surge import RATE, SurgeError, _n, _sha, _version

SCHEMA = 'sfx-surge-fx-take/1'
MAX_EFFECTS = 4
DEFAULT_TAIL_S = 1.0
MAX_TAIL_S = 10.0
MAX_JOB_S = 30.0
FED_PEAK = 0.5                 # the chain is fed the layer at this peak, so that a distortion does the same whatever the layer's gain
STORED_PEAK = 0.5              # a take is kept at this peak, with the number that puts it back in its receipt
TIMEOUT_S = 300
KEEP_DB = -90.0                # a take ends after its last frame within this of its peak, but never before the layer does
LOUD_AT_END_DB = -60.0         # a take still this loud in the tail's last 20 ms is faded over 5 ms and named
FOLD_LOSS_DB = -1.5            # a mono sound takes the mean of the sides; a mean this far under them is named
SILENT = 1e-6
NUMBER = re.compile(r'^\s*(-?\d+(?:\.\d+)?)\s*([^\d\s(][^(]*)?')
SCALES = {('s', 'ms'): 1000.0, ('ms', 's'): 0.001, ('kHz', 'Hz'): 1000.0, ('Hz', 'kHz'): 0.001}


def uses_seed(layer):
    """Whether the layer's sound depends on the sound's seed and the layer's place in it (a test renders every kind of source to see)."""
    source = layer['source']
    kind = source['type']
    return (kind in ('noise', 'drops', 'wind') or (kind == 'chip' and source.get('wave') == 'noise')
            or (kind == 'modal' and bool(source.get('detune_cents')))
            or (kind == 'sample' and (source.get('time_stretch') or {}).get('method') == 'smear'))


def _canonical(value):
    """A value with its numbers in one spelling (1 and 1.0 are the same)."""
    if isinstance(value, dict):
        return {k: _canonical(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_canonical(v) for v in value]
    return _n(value) if isinstance(value, (int, float)) and not isinstance(value, bool) else value


def tail_frames(spec):
    return int(round(float(spec.get('tail', DEFAULT_TAIL_S)) * RATE))


def key_of(layer, channels, seed, place, feeds):
    """The key of the take of `layer` (as its variant resolved it) in a sound of `channels`; `feeds` is what goes into it by content."""
    spec = layer['surge_fx']
    own = {k: v for k, v in layer.items() if k not in ('start', 'pan', 'gain_db', 'surge_fx')}
    source = dict(own['source'])
    if not source.get('cents'):
        source.pop('cents', None)                       # the resolver writes 0 into every variant after the first
    if source['type'] == 'surge':
        source = {k: source[k] for k in ('type', 'cents') if k in source}        # its take is known by its audio, not by how its notes were written
    body = {'format': 1, 'channels': channels, 'effects': _canonical(spec['effects']), 'tail_frames': tail_frames(spec),
            'layer': _canonical(dict(own, source=source)), 'feeds': _canonical(feeds)}
    if uses_seed(layer):
        body['seed'], body['place'] = seed, place
    return _sha(json.dumps(body, sort_keys=True, separators=(',', ':')).encode('utf-8'))


def load_table(skill):
    """music-production's table of Surge XT's effects: {type: {'surge', 'raw', 'params', ...}}."""
    path = Path(skill) / 'references' / 'surge-fx.json'
    try:
        types = json.loads(path.read_text(encoding='utf-8'))['types']
        return {k: v for k, v in types.items() if isinstance(v, dict) and isinstance(v.get('params'), dict)}         # Airwindows has algorithms instead
    except (OSError, ValueError, KeyError, TypeError, AttributeError):
        raise SurgeError(f'this music-production ({_version(skill)}) has no table of effects: music-skill 0.11 or later has one') from None


def host_chain(effects, table):
    """What the host is given for a layer's effects: the type, the raw value that selects it, every control of the type at what the project says or
    the table's default."""
    chain = []
    for place, fx in enumerate(effects):
        name = fx['type']
        where = f'effect {place + 1} ({name})'
        if name not in table:
            raise SurgeError(f"there is no effect '{name}' (sfx.py surge --effects lists them: {', '.join(sorted(table))})")
        spec, given = table[name], fx.get('params', {})
        params = {}
        for key, value in given.items():
            p = spec['params'].get(key)
            if p is None:
                raise SurgeError(f"{where} has no control '{key}' (it has {', '.join(spec['params'])})")
            if 'values' in p:
                if value not in p['values']:
                    raise SurgeError(f"{where}: {key} is one of {', '.join(map(str, p['values']))}, not {value!r}")
            elif isinstance(value, bool) or not isinstance(value, (int, float)) or not p['min'] <= value <= p['max']:
                raise SurgeError(f"{where}: {key} is {_n(p['min'])} to {_n(p['max'])} {p['unit']}, not {value!r}")
        for key, p in spec['params'].items():
            value = given.get(key, p['default'])
            params[p['plugin']] = value if 'values' in p else {'unit': p['unit'], 'value': float(value)}
        params.update(spec.get('fixed', {}))
        chain.append({'type': spec['surge'], 'type_raw': spec['raw'], 'params': params,
                      **({'preroll_s': spec['preroll_s']} if spec.get('preroll_s') else {})})
    return chain


def describe(spec):
    """The lines `sfx.py surge --effects TYPE` prints of one type of the table: each control with its limits and default, and what makes two recordings differ."""
    lines = []
    for name, p in spec['params'].items():
        takes = f"one of {', '.join(map(str, p['values']))}" if 'values' in p else f"{_n(p['min'])} to {_n(p['max'])} {p['unit']}"
        default = p['default'] if 'values' in p else _n(p['default'])
        lines.append(f'  {name}: {takes} (default {default})')
    for v in spec.get('varies_when', []):
        at = f"above {_n(v['above'])}" if 'above' in v else f"at {v['is']}" if 'is' in v else f"at {' or '.join(v['in'])}"
        lines.append(f"  With {v['param']} {at}, no two recordings are the same; the take keeps one.")
    return lines


def status(config, skill):
    """What `doctor` says of Surge XT's effects, which only layers with "surge_fx" need."""
    if skill is None:
        return 'not found (only layers with effects need them)'
    if config is None:
        return 'give --config to check them (only layers with effects need them)'
    try:
        Effects(None, config, skill)._locate()
        return f'OK ({len(load_table(skill))} types)'
    except SurgeError as error:
        return str(error)


def _shown(text, unit):
    m = NUMBER.match(str(text))
    if not m:
        return None
    shown = (m.group(2) or '').strip()
    value = float(m.group(1))
    return value if shown in (unit, '') else value * SCALES[(shown, unit)] if (shown, unit) in SCALES else None


def check_report(effects, table, report):
    """Raise unless the host's report is the chain asked: each effect its type, every control reported and, where it reads as a number, at what was asked."""
    if not isinstance(report, list) or len(report) != len(effects):
        raise SurgeError('Surge XT Effects reported another chain than the one asked')
    for fx, got in zip(effects, report):
        spec = table[fx['type']]
        shown = got.get('shown') if isinstance(got, dict) else None
        if not isinstance(shown, dict) or got.get('type') != spec['surge']:
            raise SurgeError(f"Surge XT Effects ran another effect than {fx['type']}")
        for name, p in spec['params'].items():
            if p['plugin'] not in shown:
                raise SurgeError(f"Surge XT Effects did not report {name} of {fx['type']}")
            asked = fx.get('params', {}).get(name, p['default'])
            text = shown[p['plugin']]
            if 'values' in p:
                if str(text) != str(asked):
                    raise SurgeError(f"Surge XT Effects shows {name} of {fx['type']} as {text!r}, not {asked!r}")
            elif not p.get('shown_by_mode'):                      # Nimbus shows two of its controls by its mode
                value = _shown(text, p['unit'])
                step = (p['max'] - p['min']) / max(p.get('steps', 1001) - 1, 1)           # a stepped control shows the step nearest
                if value is None or abs(value - float(asked)) > max(0.05 * abs(float(asked)), step) + 0.01:
                    raise SurgeError(f"Surge XT Effects shows {name} of {fx['type']} as {text!r}, not {asked} {p['unit']}")


class Effects(surge.Provider):
    """The effect takes of one project, in `folder` (surge.Provider's: the takes of its notes are kept there too)."""

    ENTRY, SCRIPT, PLUGIN = 'surge_fx', 'surgefx_host.py', 'Surge XT Effects'
    MISSING = "this music-production configuration has no Surge XT Effects: music-skill 0.11 or later installs them (its bootstrap.py)"
    SINCE = ': music-skill 0.11 or later has it'

    def __init__(self, folder, config=None, music_skill=None, record=False, work=None):
        super().__init__(folder, config, music_skill, record, work)
        self.uses = {}                  # key -> [(sound, variant, layer)]
        self.named = []                 # what a listener should know of the takes played (a faded tail, a mono fold), from their receipts
        self.context = None             # (sound id, variant) of the layers now rendered
        self._table = None

    def table(self):
        if self._table is None:
            self._table = load_table(self._skill())
        return self._table

    def _receipt(self, key):
        self._folder_given()
        path = self.folder / f'{key}.json'
        if not os.path.lexists(path):
            return None
        self._no_link(path)
        try:
            data = json.loads(path.read_text(encoding='utf-8'))
        except (OSError, ValueError):
            data = None
        if not (isinstance(data, dict) and data.get('schema') == SCHEMA and data.get('key') == key and isinstance(data.get('wav'), str)
                and surge.WAV_NAME.match(data['wav']) and data.get('wav_sha256') == data['wav'][:-4] and isinstance(data.get('effects'), list)
                and isinstance(data.get('scale'), (int, float)) and isinstance(data.get('made_with'), dict)):
            raise SurgeError(f'{path.name} in {surge.FOLDER} is not an effect take this skill wrote: move it out of the folder')
        return data

    def _called(self, receipt):
        return receipt['effects'][0]['type']

    def _folder_given(self):
        if self.folder is None:
            raise SurgeError(f"a layer's effect take lives in {surge.FOLDER} beside the project file: render it with sfx.py render")
        self._no_link(self.folder)

    def key(self, layer, channels, seed, place, feeds):
        return key_of(layer, channels, seed, place, feeds)

    def check(self, layer, key):
        """Before a render makes its folder: this take is there, or may be recorded."""
        receipt = self._receipt(key) if key is not None else None
        if receipt is not None:
            missing = self._missing(receipt)
            if missing:
                raise missing
        elif not self.record:
            raise self._no_take(layer)
        else:
            self._locate()
            host_chain(layer['surge_fx']['effects'], self.table())
            seconds = float(layer['length']) + tail_frames(layer['surge_fx']) / RATE
            if seconds > MAX_JOB_S:
                raise SurgeError(f'a layer and the tail of its effects are {seconds:.1f} s together: at most {MAX_JOB_S:g} s go through effects')

    @staticmethod
    def _no_take(layer):
        names = ', '.join(fx['type'] for fx in layer['surge_fx']['effects'])
        return SurgeError(f"its effects ({names}) have no recorded take: render with --record-takes --config CONFIG to record one, or bring back the project's {surge.FOLDER} folder")

    def apply(self, layer, dry, channels, place, key, credit=None):
        """The wet layer (n frames for a mono sound, n x 2 for a stereo one) for `dry`, its own signal at unit gain."""
        receipt = self._receipt(key) if key not in self.done else None
        if key not in self.done:
            if receipt is None:
                if not self.record:
                    raise self._no_take(layer)
                receipt = self._record_take(layer, dry, channels, key, credit)
            self.done[key] = self._read_take(receipt, channels)
            self.used[key] = receipt
            self.named += receipt.get('named', [])
        self.uses.setdefault(key, []).append([*(self.context or ('', 0)), place])
        wet = self.done[key]
        frames = max(len(dry), len(wet))
        out = np.zeros((frames,) + wet.shape[1:])
        out[:len(wet)] = wet
        return out

    def _read_take(self, receipt, channels):
        path = self.folder / receipt['wav']
        missing = self._missing(receipt)
        if missing:
            raise missing
        data = path.read_bytes()
        if len(data) > 1024 + (int(receipt.get('frames', 0)) + 2) * 6 or _sha(data) != receipt['wav_sha256']:
            raise SurgeError(f"the recording of take {receipt['key'][:12]} ({receipt['effects'][0]['type']}) has changed since it was recorded: put the original back, or "
                             f"move {receipt['wav']} and its receipt out of the folder and record the take again")
        x, info = wav.decode(data)
        if info['rate'] != RATE or info['channels'] != channels or len(x) != receipt.get('frames'):
            raise SurgeError(f"the recording of take {receipt['key'][:12]} is not the 48 kHz take of {receipt.get('frames')} frames its receipt names")
        x = np.asarray(x, dtype=np.float64) * float(receipt['scale'])
        return x[:, 0] if channels == 1 else x

    def _record_take(self, layer, dry, channels, key, credit):
        plugin, pylib, host, skill = self._locate()
        if self.work is None:
            raise SurgeError('an effect take is recorded by a render (sfx.py render --record-takes), which gives it a folder to work in')
        self._no_link(self.folder)
        self.folder.mkdir(parents=True, exist_ok=True)
        self._no_link(self.folder / '.lock')
        from .samples import locked
        with locked(self.folder):
            found = self._receipt(key)                  # another render may have recorded it while this one waited
            return found if found is not None else self._run(layer, dry, channels, key, credit, plugin, pylib, host, skill)

    def _run(self, layer, dry, channels, key, credit, plugin, pylib, host, skill):
        spec = layer['surge_fx']
        effects = spec['effects']
        chain = host_chain(effects, self.table())
        mono_in = dry.ndim == 1
        sides = np.stack([dry, dry], axis=1) if mono_in else dry
        peak = float(np.max(np.abs(sides))) if len(sides) else 0.0
        if peak <= SILENT:
            raise SurgeError(f"its layer is silent, so there is nothing for the effects ({effects[0]['type']}) to work on")
        tail = tail_frames(spec)
        fed = np.concatenate([sides * (FED_PEAK / peak), np.zeros((tail, 2))])
        wet, report = self._through_host(fed, chain, plugin, pylib, host)
        check_report(effects, self.table(), report)
        kept = wet.mean(axis=1) if channels == 1 else wet * (math.sqrt(0.5) if mono_in else 1.0)
        top = float(np.max(np.abs(kept)))
        if top <= SILENT < float(np.max(np.abs(wet))):
            raise SurgeError(f"the effects ({effects[0]['type']}) cancel in the middle of a mono sound: lower their width, or make the sound stereo")
        named = []
        if top > SILENT:
            kept = self._tidy(kept, wet, len(sides), tail, effects, named)
            top = float(np.max(np.abs(kept)))
        if top <= SILENT:
            raise SurgeError(f"the effects ({effects[0]['type']}) left the layer silent: raise their mix or output, or give a longer `tail`")
        encoded = wav.encode(kept * (STORED_PEAK / top), rate=RATE, bits=24, dither=False)
        digest = _sha(encoded)
        final = self.folder / f'{digest}.wav'
        self._no_link(final)
        if not os.path.lexists(final):
            self._publish(encoded, final)
        elif final.read_bytes() != encoded:
            raise SurgeError(f'{final.name} in {surge.FOLDER} is named like this take but holds other audio: move it out of the folder and record again')
        receipt = {'schema': SCHEMA, 'key': key, 'effects': [{'type': fx['type'], 'params': {k: v for k, v in zip(self.table()[fx['type']]['params'], self._values(fx))}} for fx in effects],
                   'tail': _n(spec.get('tail', DEFAULT_TAIL_S)), 'channels': channels, 'frames': int(len(kept)), 'wav': final.name, 'wav_sha256': digest,
                   'scale': top * peak / (STORED_PEAK * FED_PEAK),
                   'made_with': {'surge_fx': self.config['surge_fx'].get('version'), 'plugin_sha256': self.config['surge_fx'].get('sha256'),
                                 'pedalboard': self.config['pedalboard'].get('version'), 'host_sha256': _sha(host.read_bytes()),
                                 'table_sha256': _sha((skill / 'references' / 'surge-fx.json').read_bytes()), 'music_production': _version(skill)}}
        if credit:
            receipt['credit'] = credit
        if named:
            receipt['named'] = named
        self._publish((json.dumps(receipt, indent=1) + '\n').encode('utf-8'), self.folder / f'{key}.json')
        self.recorded += 1
        return receipt

    def _values(self, fx):
        spec = self.table()[fx['type']]
        return [fx.get('params', {}).get(name, p['default']) for name, p in spec['params'].items()]

    def _through_host(self, fed, chain, plugin, pylib, host):
        work = Path(self.work).absolute()
        self._no_link(work.parent)
        self._no_link(work)
        work.mkdir(parents=True, exist_ok=True)
        hidden = self.folder / '.gdignore'
        if not os.path.lexists(hidden):
            with open(hidden, 'xb'):
                pass
        raw_in, raw_out, report_file, job_file = (work / n for n in ('fx_in.f32', 'fx_out.f32', 'fx_report.json', 'fx_job.json'))
        files = (raw_in, raw_out, report_file, job_file)
        for path in files:
            self._no_link(path)
        try:
            surge._write(raw_in, np.asarray(fed, dtype='<f4').tobytes())
            surge._write(job_file, json.dumps({'plugin': str(plugin), 'pylib': str(pylib), 'input': str(raw_in), 'output': str(raw_out), 'report': str(report_file),
                                               'rate': RATE, 'chain': chain}).encode('utf-8'))
            try:
                proc = subprocess.run([sys.executable, str(host), str(job_file)], cwd=str(host.parent), capture_output=True, text=True, encoding='utf-8',
                                      errors='replace', env=mpbridge.child_env(), timeout=TIMEOUT_S, stdin=subprocess.DEVNULL)
            except subprocess.TimeoutExpired:
                raise SurgeError(f'Surge XT Effects did not finish in {TIMEOUT_S} s') from None
            if proc.returncode != 0:
                raise SurgeError(f"Surge XT Effects failed: {(proc.stdout + proc.stderr).strip()[-300:]}")
            try:
                wet = np.fromfile(raw_out, dtype='<f4').reshape(-1, 2).astype(np.float64)
                report = json.loads(report_file.read_text(encoding='utf-8'))
            except (OSError, ValueError) as error:
                raise SurgeError(f'Surge XT Effects left no audio or report that can be read ({error})') from None
        finally:
            for path in files:                              # what the host was given and wrote goes no further than this take
                if os.path.lexists(path) and not surge.is_link(path):
                    surge._write(path, b'')
        if len(wet) != len(fed) or not np.isfinite(wet).all():
            raise SurgeError('Surge XT Effects returned audio of another length, or that is not finite')
        return wet, report

    def _tidy(self, kept, wet, frames, tail, effects, named):
        """The take cut after its last audible frame, but never before the layer's own end; a tail still loud where it was cut off is faded and named."""
        level = np.abs(kept) if kept.ndim == 1 else np.max(np.abs(kept), axis=1)
        peak = float(np.max(level))
        last = int(np.nonzero(level >= peak * 10 ** (KEEP_DB / 20))[0][-1]) + 1
        end = level[-min(int(0.02 * RATE), tail):] if tail else level[-2:]           # with no tail its last frames, which a layer's own end has closed
        if float(np.max(end)) >= peak * 10 ** (LOUD_AT_END_DB / 20):
            m = min(int(0.005 * RATE), tail or len(kept))
            ramp = np.linspace(1.0, 0.0, m)
            kept = kept.copy()
            kept[-m:] *= ramp if kept.ndim == 1 else ramp[:, None]
            named.append(f"{effects[0]['type']} still sounds where its tail of {tail / RATE:g} s ends: give it a longer `tail`")
            last = len(kept)
        if kept.ndim == 1:
            both = float(np.sqrt(np.mean(wet ** 2)))
            mono = float(np.sqrt(np.mean(kept ** 2)))
            if both > 0 and 20 * math.log10(max(mono, 1e-12) / both) <= FOLD_LOSS_DB:
                named.append(f"{effects[0]['type']} loses {-20 * math.log10(max(mono, 1e-12) / both):.1f} dB in the middle of a mono sound: lower its width, or make the sound stereo")
        return kept[:max(last, frames)]

    def listing(self):
        return [{'take': key, 'wav': r['wav'], 'wav_sha256': r['wav_sha256'], 'effects': r['effects'], 'made_with': r['made_with'],
                 'used_by': [{'sound': s, 'variant': v + 1, 'layer': i + 1} for s, v, i in self.uses.get(key, [])]}
                for key, r in sorted(self.used.items())]
