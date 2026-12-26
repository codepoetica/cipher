import { describe, expect, it } from "vitest";
import { categoryChips } from "./categories";

describe("categoryChips", () => {
  it("新增分类不在全局列表时也出现在 chip 列表（表单内即时反馈）", () => {
    expect(categoryChips(["工作"], ["工作", "私人"])).toEqual(["工作", "私人"]);
  });

  it("全局分类顺序保持在前，新分类按选择顺序追加", () => {
    expect(categoryChips(["邮箱", "工作"], ["工作", "邮箱", "社交", "私人"])).toEqual(["邮箱", "工作", "社交", "私人"]);
  });

  it("已选与全局重复的分类不重复出现", () => {
    expect(categoryChips(["工作", "邮箱"], ["邮箱", "工作"])).toEqual(["工作", "邮箱"]);
  });

  it("跳过空串分类，避免渲染空 chip", () => {
    expect(categoryChips(["工作"], ["", "私人", ""])).toEqual(["工作", "私人"]);
  });

  it("selected 为空时退化为全局列表", () => {
    expect(categoryChips(["工作", "邮箱"], [])).toEqual(["工作", "邮箱"]);
  });
});
