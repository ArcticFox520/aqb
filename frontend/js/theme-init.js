(function () {
  var theme = "dark";
  try {
    var saved = localStorage.getItem("aqb.theme");
    if (saved === "light" || saved === "dark") {
      theme = saved;
    }
  } catch (error) {
    theme = "dark";
  }
  document.documentElement.dataset.theme = theme;
})();
