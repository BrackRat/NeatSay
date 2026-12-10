import { parseAdvancedParams } from "./doubaoParams.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

assertEq(parseAdvancedParams("{oops"), null, "bad JSON");
assertEq(parseAdvancedParams("[1]"), null, "not an object");
assertEq(parseAdvancedParams(`{"realtime": 3}`), null, "realtime must be an object");
assertEq(parseAdvancedParams(`{"offline": []}`), null, "offline must be an object");
assertEq(parseAdvancedParams("{}"), "{}", "empty object");
// Key order and whitespace don't matter.
assertEq(
  parseAdvancedParams(`{"offline": {"b": 1, "a": true}, "realtime": {}}`),
  parseAdvancedParams(`{ "realtime": {},\n "offline": { "a": true, "b": 1 } }`),
  "canonical form"
);
assertEq(
  parseAdvancedParams(`{"offline": {"a": 1}}`) === parseAdvancedParams(`{"offline": {"a": 2}}`),
  false,
  "different values differ"
);

console.log("doubaoParams ok");
