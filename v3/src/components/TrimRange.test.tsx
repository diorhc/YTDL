import { afterEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { TrimRange } from "./TrimRange";

vi.mock("react-i18next", () => ({ useTranslation: () => ({ t: (k: string) => k }) }));

afterEach(cleanup);

describe("download only a part", () => {
  it("keeps the range after the panel is folded away", async () => {
    const onChange = vi.fn();
    render(<TrimRange url="https://vimeo.com/1" duration={635} onChange={onChange} />);
    const toggle = screen.getByRole("button", { name: /download.trimTitle/ });

    fireEvent.click(toggle);
    const [start, end] = screen.getAllByRole("textbox");
    fireEvent.change(end!, { target: { value: "0:20" } });
    fireEvent.blur(end!);
    fireEvent.change(start!, { target: { value: "0:10" } });
    fireEvent.blur(start!);
    expect(onChange).toHaveBeenLastCalledWith("0:10-0:20");

    // Phones fold the panel to reach the quality list.
    await act(async () => fireEvent.click(toggle));
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(onChange).toHaveBeenLastCalledWith("0:10-0:20");
    expect(toggle.textContent).toContain("0:10 – 0:20");
  });

  it("is the whole video until a range is chosen", () => {
    const onChange = vi.fn();
    render(<TrimRange url="https://vimeo.com/1" duration={635} onChange={onChange} />);
    fireEvent.click(screen.getByRole("button", { name: /download.trimTitle/ }));
    expect(onChange).toHaveBeenLastCalledWith(undefined);
  });
});
