const input = document.querySelector("input");
async function send(action, token) {
  document.querySelector("#status").textContent =
    await browser.runtime.sendMessage({ action, token });
}
document.querySelector("form").addEventListener("submit", (event) => {
  event.preventDefault();
  send("connect", input.value);
  input.value = "";
});
document.querySelector("#stop").addEventListener("click", () => send("stop"));
send("status");
