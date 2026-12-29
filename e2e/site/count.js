// Counts a page view with Matomo, unless it is turned off in this browser.
(() => {
  const KEY = "handbook-counting";
  /** "on", "off", "asked" with "Do Not Track", or "unknown" when the choice can't be read. */
  const choice = () => {
    if (navigator.doNotTrack === "1") return "asked";
    try {
      return localStorage.getItem(KEY) === "off" ? "off" : "on";
    } catch {
      return "unknown";
    }
  };
  const choose = (wanted) => {
    try {
      if (wanted === "off") localStorage.setItem(KEY, "off");
      else localStorage.removeItem(KEY);
    } catch {
      // What was kept is read again.
    }
    return choice() === wanted;
  };

  if (choice() === "on") {
    window._paq = [
      ["disableCookies"],
      ["disableBrowserFeatureDetection"],
      ["disablePerformanceTracking"],
      ["setTrackerUrl", "https://stats.cthux.app/matomo.php"],
      ["setSiteId", "4"],
      ["trackPageView"],
    ];
    const script = document.createElement("script");
    script.src = "https://stats.cthux.app/matomo.js";
    script.async = true;
    document.head.append(script);
  }

  const place = document.getElementById("counting");
  if (!place) return;
  const button = place.querySelector("button");
  const status = place.querySelector("[role=status]");
  const never = {
    asked: "This browser asks not to be tracked, so you aren't counted.",
    unknown: "This browser doesn't let this site remember a choice, so you aren't counted.",
  };
  const show = (kept = true) => {
    const now = choice();
    button.hidden = now in never;
    button.textContent = now === "off" ? "Count me again" : "Don't count me in this browser";
    status.textContent =
      never[now] ?? (kept ? `Counting is ${now} in this browser.` : `This browser didn't keep your choice. Counting is still ${now}.`);
  };
  button.addEventListener("click", () => show(choose(choice() === "off" ? "on" : "off")));
  show();
  place.hidden = false;
})();
