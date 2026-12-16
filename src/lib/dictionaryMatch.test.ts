import {
  activeQueryFromDraft,
  matchDictionary,
  splitDraftWords,
} from "./dictionaryMatch.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`Assertion failed: ${msg}\n  got:  ${a}\n  want: ${e}`);
  }
}

assertEq(splitDraftWords("  Herness, VM，CPUI、Herness\n "), ["Herness", "VM", "CPUI"], "splitDraftWords dedupes and trims");
assertEq(activeQueryFromDraft("her"), "her", "single token query");
assertEq(activeQueryFromDraft("VM, her"), "her", "last segment query");
assertEq(activeQueryFromDraft("VM, "), "", "trailing separator clears active query");

const words = ["Herness", "VM", "CPUI", "Her", "A", "SuperHerness"];

const m1 = matchDictionary(words, "her");
assertEq(
  m1.map((m) => [m.word, m.kind, m.word.slice(m.highlightStart, m.highlightEnd)]),
  [
    ["Her", "exact-ci", "Her"],
    ["Herness", "prefix", "Her"],
    ["SuperHerness", "contains", "Her"],
  ],
  "ranks exact-ci > prefix > contains and highlights matched slice"
);

const m2 = matchDictionary(words, "Herness");
assertEq(
  m2.map((m) => [m.word, m.kind]),
  [
    ["Herness", "exact"],
    ["SuperHerness", "contains"],
    ["Her", "contained"],
  ],
  "ranks exact first, includes longer contains and shorter contained (>=2 chars), skips 1-char 'A'"
);

assertEq(matchDictionary(words, "Kubernetes"), [], "no match returns empty");
assertEq(matchDictionary(words, "   "), [], "whitespace query returns empty");

console.log("dictionaryMatch ok");
