import { createContext, useContext } from "react";
import type { Route } from "./routes";

/** Switch the page from anywhere, such as a sheet's "Open History" button. */
export const NavigateContext = createContext<(route: Route) => void>(() => {});

export const useNavigate = () => useContext(NavigateContext);
