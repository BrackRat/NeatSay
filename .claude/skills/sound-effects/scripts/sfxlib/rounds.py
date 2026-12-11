"""What changed between two renders of one project, for the audition page (audition.build with `previous`).

A sound is the same where its masters are byte for byte the earlier ones; "its level moved" where each master is the earlier
one by one gain, which the set's level does to every sound when one of them changes; changed where not, also where the set's
limiter moved its peaks and where its own trim was asked for; new where the earlier render has none of its name, or it has
become a loop or a one-shot. The earlier render is read and never written."""
import hashlib
import math
from pathlib import Path

import numpy as np

from . import record

RESIDUAL_DB = -80.0         # masters this alike after one gain differ in level only (their dither is at -114 dB and under)
GAINS_AGREE_DB = 0.1        # the set's level moves a sound's variants together
DITHER_RMS = 4 / 2 ** 23    # the dither of two 24-bit files, which is all a very quiet sound differs by


class RoundError(ValueError):
    """The render named as the earlier one cannot be compared with this one."""


def identity(folder):
    """Which render a folder is, whatever it is called: the first 12 hex digits of the SHA-256 of its resolved.json."""
    return hashlib.sha256((Path(folder) / 'resolved.json').read_bytes()).hexdigest()[:12]


def load(folder, this, ids, partial=False):
    """The earlier render `folder` ({'folder', 'resolved', 'id'}), checked: a render, whole (not made with --sound), no link, not
    the new one (`this`, with the sounds `ids`), and with one of its sounds. `partial` says that the new one holds some sounds only."""
    folder = Path(folder)
    if partial:
        raise RoundError("--previous compares a whole render: leave out --sound, which finds its set's level without the other sounds")
    if not (folder / 'resolved.json').is_file():
        raise RoundError(f'{folder} is not a render folder (no resolved.json)')
    here, there = Path(this).resolve(), folder.resolve()
    if here == there or there in here.parents:
        raise RoundError(f'{folder} is the render itself or holds it: name the one before it, in a folder of its own')
    try:
        resolved = record.load(folder)
    except (record.RecordError, ValueError, KeyError) as error:
        raise RoundError(f'{folder}: {error}') from None
    if resolved.get('partial'):
        raise RoundError(f'{folder} was rendered with --sound, which finds its set\'s level without the other sounds: name a whole render')
    if not set(ids) & {s['id'] for s in resolved['sounds']}:
        raise RoundError(f'{folder} has no sound in common with this render')
    return {'folder': folder, 'resolved': resolved, 'id': identity(folder)}


def gain_between(a, b):
    """The gain in dB that turns the frames `a` into `b`, or None where they are not one audio at two levels (RESIDUAL_DB)."""
    a, b = np.asarray(a, dtype=np.float64), np.asarray(b, dtype=np.float64)
    power, total = float(np.sum(a * a)), float(np.sum(b * b))
    if a.shape != b.shape or power <= 0 or total <= 0:
        return None
    k = float(np.sum(a * b)) / power
    rest = float(np.sum((b - k * a) ** 2))
    if k <= 0 or rest > max(total * 10 ** (RESIDUAL_DB / 10), a.size * DITHER_RMS ** 2 * max(1.0, k * k)):
        return None
    return 20 * math.log10(k)


def _state(now, then, folder, other):
    """One sound's state ({'state', ...}) from its records in the two renders (`then` is None where the earlier one lacks it)."""
    if then is None or then.get('use', 'one_shot') != now.get('use', 'one_shot'):
        return {'state': 'new'}
    files = {v['n']: v['file'] for v in now['variants']}
    earlier = {v['n']: v['file'] for v in then['variants']}
    if set(files) == set(earlier):
        pairs = [((other / earlier[n]), (folder / files[n])) for n in sorted(files)]
        for pair in pairs:
            for path in pair:
                if record.is_link(path):
                    raise RoundError(f'{path} is a link: a render holds its own files, so it is not read')
        if all(a.read_bytes() == b.read_bytes() for a, b in pairs):
            return {'state': 'same'}
        if now.get('trim_db') == then.get('trim_db'):
            gains = [gain_between(record.master(other, earlier[n]), record.master(folder, files[n])) for n in sorted(files)]
            if None not in gains and max(gains) - min(gains) <= GAINS_AGREE_DB:
                return {'state': 'level', 'gain_db': sum(gains) / len(gains)}
    return {'state': 'changed', 'design_same': _design(now) == _design(then)}


def _design(sound):
    return [sound.get('channels'), sound.get('trim_db'), sound.get('loop'), [[v['n'], v['seed'], v['spec']] for v in sound['variants']]]


def states(folder, resolved, earlier):
    """{sound id: its state} of this render against the earlier one (load), and the ids only the earlier one has."""
    then = {s['id']: s for s in earlier['resolved']['sounds']}
    found = {s['id']: _state(s, then.get(s['id']), Path(folder), earlier['folder']) for s in resolved['sounds']}
    for state in found.values():
        if state.get('design_same') and resolved.get('made_by') != earlier['resolved'].get('made_by'):
            state['design_same'] = False                # the record is the same, but another version of this skill read it
    return found, sorted(set(then) - set(found))
