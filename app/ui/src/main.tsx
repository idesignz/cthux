import ReactDOM from "react-dom/client";
import App from "./App";
import { mustMove } from "./bridge";
import Stress from "./debug/Stress";
import { MoveFirst } from "./MoveFirst";
import "./styles.css";

// `#stress` is the engines' load check (debug/Stress.tsx). Moving between it
// and the app reloads the page, so each starts clean.
const stress = location.hash.startsWith("#stress");
window.addEventListener("hashchange", () => {
  if (location.hash.startsWith("#stress") !== stress) location.reload();
});

// Before anything is shown: what the app loads would start the service.
void mustMove()
  .catch(() => false)
  .then((move) => {
    // No StrictMode: its double effects would attach every terminal twice.
    ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(move ? <MoveFirst /> : stress ? <Stress /> : <App />);
  });
