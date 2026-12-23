import { useState } from "react";
import { decryptGroupMessageWire } from "@flora/client-core/fscp";

export default function Page() {
  const [state] = useState(decryptGroupMessageWire ? "red" : "red");
  return <main>{state}</main>;
}
