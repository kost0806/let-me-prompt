// 언어·테마 전환, 설치 명령 복사. 외부 요청 없음.
(function () {
  var d = document.documentElement;

  function store(k, v) {
    try { localStorage.setItem(k, v); } catch (e) {}
  }
  function stored(k) {
    try { return localStorage.getItem(k); } catch (e) { return null; }
  }

  // --- 언어 -------------------------------------------------------------------
  // 글은 .ko/.en 쌍을 CSS로 숨기고, 속성(alt, aria-label, title, content)은 data-ko-*/data-en-*에서 옮긴다.
  function applyLang(lang) {
    d.lang = lang;
    var els = document.querySelectorAll("[data-i18n]");
    for (var i = 0; i < els.length; i++) {
      var el = els[i];
      var names = el.getAttribute("data-i18n").split(" ");
      for (var j = 0; j < names.length; j++) {
        var v = el.getAttribute("data-" + lang + "-" + names[j]);
        if (v !== null) el.setAttribute(names[j], v);
      }
    }
    var t = document.querySelector("title");
    if (t) t.textContent = t.getAttribute("data-" + lang);
  }

  var langBtn = document.getElementById("lang-toggle");
  if (langBtn) {
    langBtn.addEventListener("click", function () {
      var next = d.lang === "en" ? "ko" : "en";
      store("lmp-lang", next);
      applyLang(next);
    });
  }
  applyLang(d.lang === "en" ? "en" : "ko");

  // --- 테마 -------------------------------------------------------------------
  var mq = window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
  var reduceMotion = window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  var themeBtn = document.getElementById("theme-toggle");
  var video = document.getElementById("demo-video");
  // 데모 영상도 테마에 맞는 것으로 바꾼다 (img/demo-light.*, img/demo-dark.*).
  function setVideoTheme(theme) {
    if (!video || video.getAttribute("data-theme") === theme) return;
    video.setAttribute("data-theme", theme);
    var sources = video.querySelectorAll("source");
    for (var i = 0; i < sources.length; i++) {
      sources[i].src = sources[i].getAttribute("src").replace(/demo-(light|dark)/, "demo-" + theme);
    }
    video.poster = "img/demo-" + theme + "-poster.webp";
    video.load();
    if (!reduceMotion) {
      var p = video.play();
      if (p && p.catch) p.catch(function () {});
    }
  }
  function applyTheme(theme) {
    d.setAttribute("data-theme", theme);
    if (themeBtn) themeBtn.setAttribute("aria-pressed", theme === "dark" ? "true" : "false");
    setVideoTheme(theme);
  }
  // 움직임 줄이기를 켠 사용자에게는 자동 재생하지 않는다 (영상은 포스터로 멈춰 있고, 조작 막대로 볼 수 있다).
  if (video && reduceMotion) {
    video.removeAttribute("autoplay");
    video.pause();
    video.setAttribute("controls", "");
  }
  if (video) video.setAttribute("data-theme", "light");
  applyTheme(d.getAttribute("data-theme") === "dark" ? "dark" : "light");
  if (themeBtn) {
    themeBtn.addEventListener("click", function () {
      var next = d.getAttribute("data-theme") === "dark" ? "light" : "dark";
      store("lmp-theme", next);
      applyTheme(next);
    });
  }
  if (mq) {
    var follow = function (e) {
      var s = stored("lmp-theme");
      if (s !== "light" && s !== "dark") applyTheme(e.matches ? "dark" : "light");
    };
    if (mq.addEventListener) mq.addEventListener("change", follow);
    else if (mq.addListener) mq.addListener(follow);
  }

  // --- 복사 -------------------------------------------------------------------
  function copyText(text) {
    if (navigator.clipboard && window.isSecureContext) {
      return navigator.clipboard.writeText(text);
    }
    return new Promise(function (resolve, reject) {
      var ta = document.createElement("textarea");
      ta.value = text;
      ta.setAttribute("readonly", "");
      ta.style.position = "fixed";
      ta.style.opacity = "0";
      document.body.appendChild(ta);
      ta.select();
      var ok = false;
      try { ok = document.execCommand("copy"); } catch (e) {}
      document.body.removeChild(ta);
      ok ? resolve() : reject();
    });
  }

  var btns = document.querySelectorAll("[data-copy]");
  for (var i = 0; i < btns.length; i++) {
    (function (btn) {
      btn.addEventListener("click", function () {
        var src = document.getElementById(btn.getAttribute("data-copy"));
        if (!src) return;
        // 화면에만 보이는 "$ " 표시는 빼고 복사한다.
        var clone = src.cloneNode(true);
        var marks = clone.querySelectorAll(".prompt");
        for (var k = 0; k < marks.length; k++) marks[k].parentNode.removeChild(marks[k]);
        var text = clone.textContent.replace(/\s+$/, "") + "\n";
        var status = btn.parentNode.querySelector(".copy-status");
        var en = d.lang === "en";
        copyText(text).then(function () {
          btn.classList.add("done");
          if (status) status.textContent = en ? "Copied" : "복사했어요";
          setTimeout(function () {
            btn.classList.remove("done");
            if (status) status.textContent = "";
          }, 2000);
        }, function () {
          if (status) status.textContent = en ? "Could not copy. Select the text and copy it." : "복사하지 못했어요. 글을 직접 선택해 복사하세요.";
        });
      });
    })(btns[i]);
  }

})();
