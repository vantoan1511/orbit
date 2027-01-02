(function () {
  "use strict";

  var UTM_KEYS = [
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "ref",
  ];
  var UTM_STORAGE_KEY = "orbit_utm";
  var THEME_STORAGE_KEY = "orbit-website-theme";
  var RELEASE_CACHE_KEY = "orbit_latest_release";
  var RELEASE_CACHE_TTL_MS = 15 * 60 * 1000;
  var RELEASE_API_URL =
    "https://api.github.com/repos/vantoan1511/orbit/releases/latest";
  var DEFAULT_RELEASES_URL =
    "https://github.com/vantoan1511/orbit/releases/latest";

  var OS_CONFIG = {
    windows: {
      label: "Download for Windows",
      assetKey: "windows-setup",
    },
    macos: {
      label: "Download for macOS",
      assetKey: "macos-arm64",
    },
    linux: {
      label: "Download for Linux",
      assetKey: "linux-x64",
    },
  };

  function parseUtmParams(search) {
    var result = {};
    if (typeof search !== "string" || !search) {
      return result;
    }
    var params = new URLSearchParams(search);
    for (var i = 0; i < UTM_KEYS.length; i += 1) {
      var key = UTM_KEYS[i];
      var value = params.get(key);
      if (value && value.trim()) {
        result[key] = value.trim();
      }
    }
    return result;
  }

  function appendAttributionParams(rawUrl, params, baseOrigin) {
    if (typeof rawUrl !== "string" || !rawUrl || rawUrl.charAt(0) === "#") {
      return rawUrl;
    }
    if (!params || typeof params !== "object") {
      return rawUrl;
    }
    var keys = Object.keys(params);
    if (keys.length === 0) {
      return rawUrl;
    }

    var parsed;
    try {
      parsed = new URL(rawUrl, baseOrigin || "https://vantoan1511.github.io");
    } catch (_) {
      return rawUrl;
    }

    if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
      return rawUrl;
    }

    for (var i = 0; i < UTM_KEYS.length; i += 1) {
      var key = UTM_KEYS[i];
      var val = params[key];
      if (val && !parsed.searchParams.has(key)) {
        parsed.searchParams.set(key, val);
      }
    }
    return parsed.toString();
  }

  function detectOsFromUa(userAgent) {
    if (typeof userAgent !== "string") {
      return "windows";
    }
    var ua = userAgent.toLowerCase();
    if (ua.indexOf("mac os x") !== -1 || ua.indexOf("macintosh") !== -1) {
      return "macos";
    }
    if (ua.indexOf("windows") !== -1) {
      return "windows";
    }
    if (ua.indexOf("linux") !== -1 && ua.indexOf("android") === -1) {
      return "linux";
    }
    return "windows";
  }

  function selectReleaseAssetUrls(payload) {
    if (!payload || typeof payload !== "object") {
      return null;
    }
    var tag = typeof payload.tag_name === "string" ? payload.tag_name.trim() : "";
    if (!tag || !Array.isArray(payload.assets)) {
      return null;
    }

    var assets = {};
    for (var i = 0; i < payload.assets.length; i += 1) {
      var item = payload.assets[i];
      if (!item || typeof item.name !== "string" || typeof item.browser_download_url !== "string") {
        continue;
      }
      var name = item.name;
      var url = item.browser_download_url;
      if (!/^https:\/\//i.test(url)) {
        continue;
      }
      if (/^orbit-native-.*-windows-x64-setup\.exe$/i.test(name)) {
        assets["windows-setup"] = url;
      } else if (/^orbit-.*-windows-x64-portable\.exe$/i.test(name)) {
        assets["windows-portable"] = url;
      } else if (/^orbit-.*-macos-arm64\.dmg$/i.test(name)) {
        assets["macos-arm64"] = url;
      } else if (/^orbit-.*-macos-x64\.dmg$/i.test(name)) {
        assets["macos-x64"] = url;
      } else if (/^orbit-.*-linux-x64$/i.test(name)) {
        assets["linux-x64"] = url;
      }
    }

    return {
      version: tag,
      assets: assets,
    };
  }

  function readStorage(storage, key) {
    try {
      return storage.getItem(key);
    } catch (_) {
      return null;
    }
  }

  function writeStorage(storage, key, value) {
    try {
      storage.setItem(key, value);
    } catch (_) {
      // Storage unavailable in restricted privacy contexts
    }
  }

  function initLandingPage() {
    var activeUtm = {};
    var cachedUtmRaw = readStorage(window.sessionStorage, UTM_STORAGE_KEY);
    if (cachedUtmRaw) {
      try {
        var cachedParsed = JSON.parse(cachedUtmRaw);
        if (cachedParsed && typeof cachedParsed === "object") {
          for (var i = 0; i < UTM_KEYS.length; i += 1) {
            var k = UTM_KEYS[i];
            if (typeof cachedParsed[k] === "string" && cachedParsed[k]) {
              activeUtm[k] = cachedParsed[k];
            }
          }
        }
      } catch (_) {
        // Ignore corrupt sessionStorage entry
      }
    }

    var incomingUtm = parseUtmParams(window.location.search);
    var incomingKeys = Object.keys(incomingUtm);
    for (var j = 0; j < incomingKeys.length; j += 1) {
      activeUtm[incomingKeys[j]] = incomingUtm[incomingKeys[j]];
    }
    if (Object.keys(activeUtm).length > 0) {
      writeStorage(window.sessionStorage, UTM_STORAGE_KEY, JSON.stringify(activeUtm));
    }

    function applyUtmToOutboundLinks() {
      if (Object.keys(activeUtm).length === 0) {
        return;
      }
      var links = document.querySelectorAll("a[data-utm-outbound]");
      for (var idx = 0; idx < links.length; idx += 1) {
        var link = links[idx];
        var baseHref = link.getAttribute("data-base-href") || link.getAttribute("href");
        if (!baseHref) {
          continue;
        }
        link.setAttribute("data-base-href", baseHref);
        link.setAttribute(
          "href",
          appendAttributionParams(baseHref, activeUtm, window.location.origin)
        );
      }
    }

    window.orbitTrack = function (eventName, metadata) {
      var payload = {
        event: eventName,
        timestamp: new Date().toISOString(),
        path: window.location.pathname,
        utm: Object.assign({}, activeUtm),
      };
      if (metadata && typeof metadata === "object") {
        Object.assign(payload, metadata);
      }

      if (typeof window.CustomEvent === "function") {
        window.dispatchEvent(new CustomEvent("orbit:track", { detail: payload }));
      }
      if (Array.isArray(window.dataLayer)) {
        window.dataLayer.push(
          Object.assign({}, payload, { event: "orbit_" + eventName })
        );
      }
      if (typeof window.orbitAnalyticsHandler === "function") {
        try {
          window.orbitAnalyticsHandler(payload);
        } catch (_) {
          // Never allow optional analytics hook to interrupt user interactions
        }
      }
    };

    // Delegate click tracking for declarative links
    document.addEventListener("click", function (event) {
      var target = event.target && event.target.closest ? event.target.closest("a[data-track-event]") : null;
      if (!target) {
        return;
      }
      window.orbitTrack(target.getAttribute("data-track-event"), {
        label: target.getAttribute("data-track-label") || "",
        href: target.getAttribute("href") || "",
      });
    });

    // Reusable accessible tablist wiring
    function wireTablist(tablistId, onSelect) {
      var tablist = document.getElementById(tablistId);
      if (!tablist) {
        return null;
      }
      var tabs = Array.prototype.slice.call(tablist.querySelectorAll('[role="tab"]'));

      function activateTab(tab, moveFocus, emitTrack) {
        for (var idx = 0; idx < tabs.length; idx += 1) {
          var current = tabs[idx];
          var selected = current === tab;
          current.setAttribute("aria-selected", selected ? "true" : "false");
          current.setAttribute("tabindex", selected ? "0" : "-1");
          var panelId = current.getAttribute("aria-controls");
          var panel = panelId ? document.getElementById(panelId) : null;
          if (panel) {
            panel.hidden = !selected;
          }
        }
        if (moveFocus) {
          tab.focus();
        }
        if (typeof onSelect === "function") {
          onSelect(tab, emitTrack);
        }
      }

      tablist.addEventListener("click", function (event) {
        var tab = event.target && event.target.closest ? event.target.closest('[role="tab"]') : null;
        if (tab && tabs.indexOf(tab) !== -1) {
          activateTab(tab, false, true);
        }
      });

      tablist.addEventListener("keydown", function (event) {
        var currentIndex = tabs.indexOf(document.activeElement);
        if (currentIndex === -1) {
          return;
        }
        var nextIndex = currentIndex;
        if (event.key === "ArrowRight") {
          nextIndex = (currentIndex + 1) % tabs.length;
        } else if (event.key === "ArrowLeft") {
          nextIndex = (currentIndex - 1 + tabs.length) % tabs.length;
        } else if (event.key === "Home") {
          nextIndex = 0;
        } else if (event.key === "End") {
          nextIndex = tabs.length - 1;
        } else {
          return;
        }
        event.preventDefault();
        activateTab(tabs[nextIndex], true, true);
      });

      return {
        activateByAttr: function (attrName, value) {
          for (var idx = 0; idx < tabs.length; idx += 1) {
            if (tabs[idx].getAttribute(attrName) === value) {
              activateTab(tabs[idx], false, false);
              return;
            }
          }
        },
      };
    }

    var currentRelease = {
      version: "v1.3.0",
      assets: {},
    };
    var currentOs = detectOsFromUa(window.navigator ? window.navigator.userAgent : "");

    function syncPrimaryDownloadCtas() {
      var osInfo = OS_CONFIG[currentOs] || OS_CONFIG.windows;
      var targetUrl = currentRelease.assets[osInfo.assetKey] || DEFAULT_RELEASES_URL;
      var ctas = document.querySelectorAll("[data-os-download-cta]");
      for (var idx = 0; idx < ctas.length; idx += 1) {
        var cta = ctas[idx];
        cta.setAttribute("data-release-asset", osInfo.assetKey);
        cta.setAttribute("data-base-href", targetUrl);
        cta.setAttribute(
          "href",
          appendAttributionParams(targetUrl, activeUtm, window.location.origin)
        );
        cta.textContent = osInfo.label + " (" + currentRelease.version + ")";
      }
    }

    function applyReleaseData(release) {
      if (!release || !release.version) {
        return;
      }
      currentRelease = release;

      var versionNodes = document.querySelectorAll("[data-release-version]");
      for (var idx = 0; idx < versionNodes.length; idx += 1) {
        versionNodes[idx].textContent = release.version;
      }

      var assetLinks = document.querySelectorAll("a[data-release-asset]");
      for (var a = 0; a < assetLinks.length; a += 1) {
        var link = assetLinks[a];
        var key = link.getAttribute("data-release-asset");
        var resolvedUrl = release.assets[key];
        if (resolvedUrl) {
          link.setAttribute("data-base-href", resolvedUrl);
          link.setAttribute(
            "href",
            appendAttributionParams(resolvedUrl, activeUtm, window.location.origin)
          );
        }
      }

      syncPrimaryDownloadCtas();
    }

    var osTabs = wireTablist("os-install-tabs", function (tab, emitTrack) {
      var os = tab.getAttribute("data-os-tab");
      if (os && OS_CONFIG[os]) {
        currentOs = os;
        syncPrimaryDownloadCtas();
        if (emitTrack) {
          window.orbitTrack("os_tab_switch", { os: os });
        }
      }
    });

    if (osTabs) {
      osTabs.activateByAttr("data-os-tab", currentOs);
    } else {
      syncPrimaryDownloadCtas();
    }

    var captionEl = document.getElementById("showcase-caption");
    var showcaseEmpty = document.getElementById("showcase-empty");

    function syncShowcaseEmptyState(activePanel) {
      if (!showcaseEmpty) {
        return;
      }
      var hasError = Boolean(activePanel && activePanel.classList.contains("is-error"));
      showcaseEmpty.hidden = !hasError;
    }

    var showcasePanels = document.querySelectorAll("[data-shot-panel]");
    for (var s = 0; s < showcasePanels.length; s += 1) {
      (function (panel) {
        var img = panel.querySelector("img");
        if (!img) {
          return;
        }
        if (!img.complete) {
          panel.classList.add("is-loading");
        } else if (img.naturalWidth === 0) {
          panel.classList.add("is-error");
          if (!panel.hidden) {
            syncShowcaseEmptyState(panel);
          }
        }
        img.addEventListener("load", function () {
          panel.classList.remove("is-loading", "is-error");
          if (!panel.hidden) {
            syncShowcaseEmptyState(panel);
          }
        });
        img.addEventListener("error", function () {
          panel.classList.remove("is-loading");
          panel.classList.add("is-error");
          if (!panel.hidden) {
            syncShowcaseEmptyState(panel);
          }
        });
      })(showcasePanels[s]);
    }

    var screenshotTabs = wireTablist("screenshot-tabs", function (tab, emitTrack) {
      var shot = tab.getAttribute("data-shot-tab");
      var panelId = tab.getAttribute("aria-controls");
      var panel = panelId ? document.getElementById(panelId) : null;
      if (captionEl && panel) {
        captionEl.textContent = panel.getAttribute("data-caption") || "";
      }
      syncShowcaseEmptyState(panel);
      if (emitTrack && shot) {
        window.orbitTrack("screenshot_tab_switch", { tab: shot });
      }
    });

    if (screenshotTabs) {
      var keyToShot = { "1": "logs", "2": "overview", "3": "deployments" };
      document.addEventListener("keydown", function (event) {
        if (event.ctrlKey || event.metaKey || event.altKey) {
          return;
        }
        var active = document.activeElement;
        if (
          active &&
          (active.tagName === "INPUT" ||
            active.tagName === "TEXTAREA" ||
            active.isContentEditable)
        ) {
          return;
        }
        var shotKey = keyToShot[event.key];
        if (shotKey) {
          screenshotTabs.activateByAttr("data-shot-tab", shotKey);
          return;
        }
        var lower = typeof event.key === "string" ? event.key.toLowerCase() : "";
        if (lower === "d") {
          var installSection = document.getElementById("install");
          if (installSection && typeof installSection.scrollIntoView === "function") {
            installSection.scrollIntoView({ behavior: "smooth" });
          }
        } else if (lower === "g") {
          var githubLink = document.querySelector(".nav-github");
          if (githubLink && githubLink.href) {
            window.open(githubLink.href, "_blank", "noopener,noreferrer");
          }
        }
      });
    }

    // Copy buttons with race-free timer cleanup and clipboard fallback
    var copyTimers = new WeakMap();
    var copyStatus = document.getElementById("copy-status");

    function fallbackCopyText(text) {
      var area = document.createElement("textarea");
      area.value = text;
      area.setAttribute("readonly", "");
      area.style.position = "fixed";
      area.style.left = "-9999px";
      document.body.appendChild(area);
      area.select();
      var copied = false;
      try {
        copied = document.execCommand("copy");
      } catch (_) {
        copied = false;
      }
      document.body.removeChild(area);
      return copied;
    }

    function setCopyFeedback(button, ok) {
      var prevTimer = copyTimers.get(button);
      if (prevTimer) {
        window.clearTimeout(prevTimer);
      }
      if (ok) {
        button.textContent = "Copied";
        button.classList.add("is-copied");
        if (copyStatus) {
          copyStatus.textContent = "Command copied to clipboard.";
        }
      } else {
        button.textContent = "Ctrl+C";
        button.classList.remove("is-copied");
        if (copyStatus) {
          copyStatus.textContent = "Clipboard unavailable. Press Ctrl+C to copy.";
        }
      }
      var timerId = window.setTimeout(function () {
        button.textContent = "Copy";
        button.classList.remove("is-copied");
        copyTimers.delete(button);
      }, 2000);
      copyTimers.set(button, timerId);
    }

    var copyButtons = document.querySelectorAll("[data-copy-text]");
    for (var c = 0; c < copyButtons.length; c += 1) {
      copyButtons[c].addEventListener("click", function (event) {
        var btn = event.currentTarget;
        var text = btn.getAttribute("data-copy-text") || "";
        var trackEvent = btn.getAttribute("data-track-event") || "winget_copy";
        var trackLabel = btn.getAttribute("data-track-label") || "";

        window.orbitTrack(trackEvent, { label: trackLabel, command: text });

        if (navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
          navigator.clipboard.writeText(text).then(
            function () {
              setCopyFeedback(btn, true);
            },
            function () {
              setCopyFeedback(btn, fallbackCopyText(text));
            }
          );
        } else {
          setCopyFeedback(btn, fallbackCopyText(text));
        }
      });
    }

    // Dark/Light theme toggle
    var themeBtn = document.getElementById("theme-toggle");
    var themeColorMeta = document.querySelector('meta[name="theme-color"]');

    function syncThemeUi(theme) {
      document.documentElement.setAttribute("data-theme", theme);
      if (themeBtn) {
        themeBtn.setAttribute("aria-pressed", theme === "light" ? "true" : "false");
        themeBtn.setAttribute(
          "aria-label",
          theme === "dark" ? "Switch to light theme" : "Switch to dark theme"
        );
      }
      if (themeColorMeta) {
        themeColorMeta.setAttribute("content", theme === "light" ? "#f4f3ef" : "#0c0c0e");
      }
    }

    var initialTheme =
      document.documentElement.getAttribute("data-theme") === "light" ? "light" : "dark";
    syncThemeUi(initialTheme);

    if (themeBtn) {
      themeBtn.addEventListener("click", function () {
        var nextTheme =
          document.documentElement.getAttribute("data-theme") === "light" ? "dark" : "light";
        syncThemeUi(nextTheme);
        writeStorage(window.localStorage, THEME_STORAGE_KEY, nextTheme);
        window.orbitTrack("theme_toggle", { theme: nextTheme });
      });
    }

    // Mobile navigation drawer
    var menuBtn = document.getElementById("mobile-menu-toggle");
    var drawer = document.getElementById("mobile-drawer");

    function setDrawerOpen(open) {
      if (!menuBtn || !drawer) {
        return;
      }
      menuBtn.setAttribute("aria-expanded", open ? "true" : "false");
      drawer.hidden = !open;
      drawer.classList.toggle("is-open", open);
    }

    if (menuBtn && drawer) {
      menuBtn.addEventListener("click", function () {
        var isOpen = menuBtn.getAttribute("aria-expanded") === "true";
        setDrawerOpen(!isOpen);
      });

      drawer.addEventListener("click", function (event) {
        if (event.target && event.target.closest && event.target.closest("a")) {
          setDrawerOpen(false);
        }
      });

      document.addEventListener("keydown", function (event) {
        if (event.key === "Escape" && menuBtn.getAttribute("aria-expanded") === "true") {
          setDrawerOpen(false);
          menuBtn.focus();
        }
      });
    }

    applyUtmToOutboundLinks();

    // Progressive scroll-triggered clip reveals (zero scroll-jacking, respects reduced motion)
    function initScrollReveals() {
      var reducedMotion =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (reducedMotion || typeof window.IntersectionObserver !== "function") {
        return;
      }

      var targets = document.querySelectorAll("[data-reveal]");
      if (!targets.length) {
        return;
      }

      document.documentElement.classList.add("has-reveal");

      var observer = new IntersectionObserver(
        function (entries) {
          for (var idx = 0; idx < entries.length; idx += 1) {
            if (entries[idx].isIntersecting) {
              entries[idx].target.classList.add("is-visible");
              observer.unobserve(entries[idx].target);
            }
          }
        },
        { rootMargin: "0px 0px -6% 0px", threshold: 0.06 }
      );

      for (var i = 0; i < targets.length; i += 1) {
        var el = targets[i];
        var rect = el.getBoundingClientRect();
        if (rect.top < window.innerHeight * 0.94) {
          el.classList.add("is-visible");
        } else {
          observer.observe(el);
        }
      }
    }

    initScrollReveals();

    // Auto-cycling 3-step workflow pipeline (pauses on hover/focus, respects reduced motion)
    function initPipelineShowcase() {
      var root = document.getElementById("pipeline-showcase");
      if (!root) {
        return;
      }
      var clauses = root.querySelectorAll("[data-step-clause]");
      var triggers = root.querySelectorAll("[data-step-trigger]");
      var cards = root.querySelectorAll("[data-step-card]");
      if (!clauses.length || !cards.length) {
        return;
      }

      var activeStep = 0;
      var paused = false;
      var reducedMotion =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;

      function setStep(idx) {
        activeStep = idx % cards.length;
        root.setAttribute("data-active-step", String(activeStep));
        for (var i = 0; i < clauses.length; i += 1) {
          clauses[i].classList.toggle("is-active", i === activeStep);
        }
        for (var t = 0; t < triggers.length; t += 1) {
          triggers[t].setAttribute("aria-pressed", t === activeStep ? "true" : "false");
        }
        for (var c = 0; c < cards.length; c += 1) {
          cards[c].classList.toggle("is-active", c === activeStep);
        }
      }

      for (var tIdx = 0; tIdx < triggers.length; tIdx += 1) {
        (function (index) {
          triggers[index].addEventListener("click", function () {
            setStep(index);
          });
          triggers[index].addEventListener("mouseenter", function () {
            setStep(index);
          });
        })(tIdx);
      }

      for (var cIdx = 0; cIdx < cards.length; cIdx += 1) {
        (function (index) {
          cards[index].addEventListener("click", function () {
            setStep(index);
          });
          cards[index].addEventListener("mouseenter", function () {
            setStep(index);
          });
          cards[index].addEventListener("keydown", function (event) {
            if (event.key === "Enter" || event.key === " ") {
              event.preventDefault();
              setStep(index);
            }
          });
        })(cIdx);
      }

      root.addEventListener("mouseenter", function () {
        paused = true;
      });
      root.addEventListener("mouseleave", function () {
        paused = false;
      });
      root.addEventListener("focusin", function () {
        paused = true;
      });
      root.addEventListener("focusout", function () {
        paused = false;
      });

      if (!reducedMotion) {
        window.setInterval(function () {
          if (!paused && !document.hidden) {
            setStep(activeStep + 1);
          }
        }, 4500);
      }
    }

    initPipelineShowcase();

    // Scroll-driven word-by-word blur-to-crisp manifesto reveal
    function initScrollManifesto() {
      var card = document.getElementById("scroll-manifesto");
      if (!card) {
        return;
      }
      var reducedMotion =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-reduced-motion: reduce)").matches;
      if (reducedMotion) {
        return;
      }

      document.documentElement.classList.add("has-scroll-quote");
      var scheduled = false;

      function updateProgress() {
        scheduled = false;
        var rect = card.getBoundingClientRect();
        var vh = window.innerHeight || 900;
        var startY = vh * 0.85;
        var endY = vh * 0.22;
        var raw = (startY - rect.top) / Math.max(1, startY - endY);
        var clamped = Math.max(0, Math.min(1, raw));
        card.style.setProperty("--quote-progress", clamped.toFixed(3));
      }

      function onScroll() {
        if (!scheduled) {
          scheduled = true;
          window.requestAnimationFrame(updateProgress);
        }
      }

      updateProgress();
      window.addEventListener("scroll", onScroll, { passive: true });
      window.addEventListener("resize", onScroll, { passive: true });
    }

    initScrollManifesto();

    // Optional non-blocking GitHub latest release hydration (3s timeout, 15m cache)
    function hydrateLatestRelease() {
      var cachedRaw = readStorage(window.sessionStorage, RELEASE_CACHE_KEY);
      if (cachedRaw) {
        try {
          var cached = JSON.parse(cachedRaw);
          if (
            cached &&
            typeof cached.fetchedAt === "number" &&
            Date.now() - cached.fetchedAt < RELEASE_CACHE_TTL_MS &&
            cached.data
          ) {
            applyReleaseData(cached.data);
            return;
          }
        } catch (_) {
          // Ignore malformed cache
        }
      }

      if (typeof window.fetch !== "function" || typeof window.AbortController !== "function") {
        return;
      }

      var controller = new AbortController();
      var timeoutId = window.setTimeout(function () {
        controller.abort();
      }, 3000);

      window
        .fetch(RELEASE_API_URL, {
          headers: { Accept: "application/vnd.github+json" },
          signal: controller.signal,
        })
        .then(function (resp) {
          window.clearTimeout(timeoutId);
          if (!resp.ok) {
            return null;
          }
          return resp.json();
        })
        .then(function (json) {
          var mapped = selectReleaseAssetUrls(json);
          if (!mapped) {
            return;
          }
          writeStorage(
            window.sessionStorage,
            RELEASE_CACHE_KEY,
            JSON.stringify({ fetchedAt: Date.now(), data: mapped })
          );
          applyReleaseData(mapped);
        })
        .catch(function () {
          window.clearTimeout(timeoutId);
          // Graceful static fallback: keep default fallback version & /releases/latest links
        });
    }

    hydrateLatestRelease();
  }

  if (typeof module !== "undefined" && module.exports) {
    module.exports = {
      UTM_KEYS: UTM_KEYS,
      parseUtmParams: parseUtmParams,
      appendAttributionParams: appendAttributionParams,
      detectOsFromUa: detectOsFromUa,
      selectReleaseAssetUrls: selectReleaseAssetUrls,
    };
  }

  if (typeof window !== "undefined" && typeof document !== "undefined") {
    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", initLandingPage);
    } else {
      initLandingPage();
    }
  }
})();
