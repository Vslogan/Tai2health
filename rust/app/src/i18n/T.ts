// <T k="key" :p="{…}">: a text with marks, or with an element inside the sentence. `{name}` takes the slot of that name
// when there is one (an input, a link), else the parameter. `:n` picks the plural form of the key.
import { defineComponent, h, type PropType, type VNodeChild } from "vue";
import { tn, template, type Key, type Params, type PluralKey } from ".";
import { fill, parts } from "./core";

export default defineComponent({
  name: "T",
  props: {
    k: { type: String as PropType<Key | PluralKey>, required: true },
    p: { type: Object as PropType<Params>, default: undefined },
    n: { type: Number, default: undefined },
  },
  setup(props, { slots }) {
    return () => {
      // Plural: the form is picked first, its placeholders are filled below like any other.
      const text = props.n === undefined ? template(props.k) : tn(props.k as PluralKey, props.n, { n: "{n}" });
      const p = props.n === undefined ? props.p : { n: props.n, ...props.p };
      const inner = (s: string): VNodeChild[] =>
        s.split(/(\{\w+\})/).filter(Boolean).map((x) => {
          const slot = x.startsWith("{") && slots[x.slice(1, -1)];
          return slot ? slot() : fill(x, p);
        });
      return parts(text, true).map(({ t, c }) => (c === "b" ? h("b", inner(t)) : c ? h("span", { class: c }, inner(t)) : inner(t)));
    };
  },
});
