import Link from "next/link";
import { PageHead } from "@/components/Bits";

export default function NotFound() {
  return (
    <PageHead title="Nothing to click here" lead="This page does not exist, or it has moved.">
      <p className="cta">
        <Link className="btn dark" href="/">
          Go to the home page
        </Link>
      </p>
    </PageHead>
  );
}
