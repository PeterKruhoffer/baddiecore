import { Bricolage_Grotesque, Source_Serif_4 } from "next/font/google";
import "../styles/site.css";

const display = Bricolage_Grotesque({ subsets: ["latin"] });
const serif = Source_Serif_4({ subsets: ["latin"], style: ["normal", "italic"] });

export default function App({ Component, pageProps }) {
  return (
    <>
      <style jsx global>{`:root { --display: ${display.style.fontFamily}; --serif: ${serif.style.fontFamily}; }`}</style>
      <Component {...pageProps} />
    </>
  );
}
