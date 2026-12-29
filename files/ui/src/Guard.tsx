import { Component, type ReactNode } from "react";

/** A part that breaks says so in its own place; the rest of the window keeps working. */
export class Guard extends Component<{ children: ReactNode }, { bad: string | null }> {
  state = { bad: null as string | null };
  static getDerivedStateFromError(e: unknown) {
    return { bad: e instanceof Error ? e.message : String(e) };
  }
  render() {
    if (this.state.bad === null) return this.props.children;
    return (
      <div className="broken" role="alert">
        <b>This part stopped working</b>
        <small>{this.state.bad}</small>
        <button onClick={() => this.setState({ bad: null })}>Try again</button>
      </div>
    );
  }
}
