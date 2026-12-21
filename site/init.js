// 첫 화면을 그리기 전에 언어·테마를 정한다 (깜박임 방지).
// 언어: 버튼으로 고른 것(저장됨) → 브라우저 언어 목록에서 먼저 나오는 한국어·영어 → 영어. 테마: 저장한 선택 → 시스템.
(function () {
  var d = document.documentElement;
  var lang = null, theme = null;
  try {
    lang = localStorage.getItem("lmp-lang");
    theme = localStorage.getItem("lmp-theme");
  } catch (e) {}
  if (lang !== "ko" && lang !== "en") {
    lang = "en";
    var prefs = navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language || ""];
    for (var i = 0; i < prefs.length; i++) {
      var m = /^(ko|en)(-|$)/i.exec(prefs[i]);
      if (m) {
        lang = m[1].toLowerCase();
        break;
      }
    }
  }
  d.lang = lang;
  if (theme !== "light" && theme !== "dark") {
    theme = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  d.setAttribute("data-theme", theme);
  d.classList.add("js");
})();
