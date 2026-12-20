import { createContext, useContext } from "react";

/** False while the tab a component sits on is hidden. Tabs stay loaded, so effects keep running. */
export const ViewActive = createContext(true);
export const useViewActive = () => useContext(ViewActive);
