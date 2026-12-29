import { isSafeExternalUrl, isValidGithubLogin, parseSponsorsData, resolveSponsorAssetUrl } from "./sponsors.ts";

function assertEq<T>(actual: T, expected: T, msg: string): void {
  if (actual !== expected) {
    throw new Error(`Assertion failed: ${msg} (got ${String(actual)}, want ${String(expected)})`);
  }
}

assertEq(isSafeExternalUrl("https://afdian.com/a/neatsay"), true, "https url allowed for payment methods");
assertEq(isSafeExternalUrl("http://example.com"), false, "http url rejected");
assertEq(isSafeExternalUrl("javascript:alert(1)"), false, "javascript url rejected");

assertEq(
  resolveSponsorAssetUrl("/sponsors/wwxiaoqi.png", "https://neatsay.app"),
  "https://neatsay.app/sponsors/wwxiaoqi.png",
  "relative first-party avatar resolved against production origin",
);
assertEq(
  resolveSponsorAssetUrl("/community/wechat-sponsor.jpg", "http://localhost:4321"),
  "http://localhost:4321/community/wechat-sponsor.jpg",
  "relative qr resolved against local origin",
);
assertEq(
  resolveSponsorAssetUrl("https://avatars.githubusercontent.com/u/1", "https://neatsay.app"),
  undefined,
  "third-party avatar url rejected to protect privacy",
);
assertEq(resolveSponsorAssetUrl("//evil.example/a.png", "https://neatsay.app"), undefined, "protocol-relative url rejected");
assertEq(resolveSponsorAssetUrl("javascript:alert(1)", "https://neatsay.app"), undefined, "unsafe asset rejected");

assertEq(isValidGithubLogin("lianwusuoai"), true, "valid github login");
assertEq(isValidGithubLogin("-bad"), false, "leading hyphen rejected");
assertEq(isValidGithubLogin("a/b"), false, "slash rejected");

const parsed = parseSponsorsData(
  {
    description: "请作者喝杯咖啡",
    noteHint: "赞赏备注昵称",
    methods: [
      { id: "wechat", type: "qr", label: "微信赞赏", image: "/community/wechat-sponsor.jpg" },
      { id: "afdian", type: "link", label: "爱发电", url: "https://afdian.com/a/neatsay", display: "afdian.com" },
      { id: "bad", type: "link", label: "坏链接", url: "javascript:void(0)" },
    ],
    sponsors: [
      { name: "wwxiaoqi", avatar: "/sponsors/wwxiaoqi.png", date: "2026-12-29", url: "https://github.com/wwxiaoqi" },
      { name: "小明", avatar: "https://thirdparty.example/a.png", note: "很好用" },
      { name: "   " },
    ],
    contributors: [
      { github: "lianwusuoai", avatar: "/contributors/lianwusuoai.png", note: "积极提交 Issue" },
      { github: "octocat" },
      { github: "../evil" },
    ],
  },
  "https://neatsay.app",
);

if (!parsed) throw new Error("expected parsed sponsors data");
assertEq(parsed.methods.length, 2, "invalid link method filtered");
const firstMethod = parsed.methods[0];
assertEq(firstMethod.type, "qr", "first method is qr");
if (firstMethod.type !== "qr") throw new Error("expected qr method");
assertEq(firstMethod.image, "https://neatsay.app/community/wechat-sponsor.jpg", "qr image resolved");
assertEq(parsed.methods[1].type, "link", "second method is link");

assertEq(parsed.sponsors.length, 2, "blank sponsor filtered");
assertEq(parsed.sponsors[0].name, "wwxiaoqi", "first sponsor name");
assertEq(parsed.sponsors[0].avatar, "https://neatsay.app/sponsors/wwxiaoqi.png", "first sponsor avatar");
assertEq(parsed.sponsors[0].date, "2026-12-29", "first sponsor date");
assertEq("url" in parsed.sponsors[0], false, "sponsor external url is never kept");
assertEq(parsed.sponsors[1].avatar, undefined, "third-party avatar stripped");
assertEq(parsed.sponsors[1].note, "很好用", "second sponsor note");

assertEq(parsed.contributors.length, 2, "invalid github login filtered");
assertEq(parsed.contributors[0].github, "lianwusuoai", "first contributor github");
assertEq(parsed.contributors[0].avatar, "https://neatsay.app/contributors/lianwusuoai.png", "local contributor avatar");
assertEq(parsed.contributors[0].url, "https://github.com/lianwusuoai", "contributor github url");
assertEq(parsed.contributors[1].avatar, "https://github.com/octocat.png?size=96", "fallback github avatar");

console.log("sponsors.test.ts: all checks passed");
