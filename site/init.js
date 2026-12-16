// 첫 화면을 그리기 전에 언어·테마를 정한다 (깜박임 방지). 저장한 선택이 없으면 한국어, 시스템 테마.
(function () {
  var d = document.documentElement;
  var lang = null, theme = null;
  try {
    lang = localStorage.getItem("lmp-lang");
    theme = localStorage.getItem("lmp-theme");
  } catch (e) {}
  d.lang = lang === "en" ? "en" : "ko";
  if (theme !== "light" && theme !== "dark") {
    theme = window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  }
  d.setAttribute("data-theme", theme);
  d.classList.add("js");
})();
