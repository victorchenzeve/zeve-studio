import { open } from "@tauri-apps/plugin-dialog";
import { useState } from "react";
import { api, errText, Mode, SettingsView } from "../api";

export default function Settings({ settings, onSaved }: { settings: SettingsView; onSaved: () => void }) {
  const [mode, setMode] = useState<Mode>(settings.mode);
  const [relayUrl, setRelayUrl] = useState(settings.relay_base_url);
  const [saveDir, setSaveDir] = useState(settings.save_dir);
  const [keys, setKeys] = useState({ relay: "", ark: "", dashscope: "" });
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [busy, setBusy] = useState(false);

  const pickDir = async () => {
    const d = await open({ directory: true, defaultPath: saveDir });
    if (typeof d === "string") setSaveDir(d);
  };

  const save = async () => {
    setBusy(true);
    setMsg(null);
    try {
      for (const [name, value] of Object.entries(keys)) {
        if (value.trim()) await api.setKey(name, value.trim());
      }
      await api.saveSettings(mode, relayUrl, saveDir);
      setKeys({ relay: "", ark: "", dashscope: "" });
      onSaved();
      setMsg({ ok: true, text: "已保存" });
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    } finally {
      setBusy(false);
    }
  };

  const test = async () => {
    setBusy(true);
    setMsg(null);
    try {
      await save();
      setMsg({ ok: true, text: await api.testConnection() });
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    } finally {
      setBusy(false);
    }
  };

  const clearKey = async (name: string) => {
    try {
      await api.setKey(name, null);
      onSaved();
    } catch (e) {
      setMsg({ ok: false, text: errText(e) });
    }
  };

  const keyField = (name: "relay" | "ark" | "dashscope", label: string, placeholder: string) => (
    <div className="field">
      <label>{label}</label>
      <div className="inline">
        <input
          type="password"
          autoComplete="off"
          value={keys[name]}
          placeholder={settings.keys[name] ? "已保存（留空则不修改）" : placeholder}
          onChange={(e) => setKeys({ ...keys, [name]: e.target.value })}
        />
        {settings.keys[name] && (
          <button className="ghost" onClick={() => clearKey(name)}>
            清除
          </button>
        )}
      </div>
    </div>
  );

  return (
    <div className="page settings">
      <h2>设置</h2>

      <div className="field">
        <label>调用方式</label>
        <div className="seg">
          <button className={mode === "relay" ? "on" : ""} onClick={() => setMode("relay")}>
            中转站
          </button>
          <button className={mode === "direct" ? "on" : ""} onClick={() => setMode("direct")}>
            直连厂商
          </button>
        </div>
        <p className="hint">
          {mode === "relay"
            ? "用中转站的一把密钥调用所有模型，余额和计费在中转站。"
            : "直接填写火山方舟、阿里百炼的密钥，费用由厂商账户扣。"}
        </p>
      </div>

      {mode === "relay" ? (
        <>
          <div className="field">
            <label>中转站地址</label>
            <input value={relayUrl} placeholder="https://你的中转站域名" onChange={(e) => setRelayUrl(e.target.value)} />
          </div>
          {keyField("relay", "中转站密钥", "sk-...")}
        </>
      ) : (
        <>
          {keyField("ark", "火山方舟密钥（Seedream / Seedance）", "ARK API Key")}
          {keyField("dashscope", "阿里百炼密钥（Qwen-Image）", "DashScope API Key")}
        </>
      )}

      <div className="field">
        <label>保存文件夹</label>
        <div className="inline">
          <input value={saveDir} onChange={(e) => setSaveDir(e.target.value)} />
          <button className="ghost" onClick={pickDir}>
            选择…
          </button>
        </div>
        <p className="hint">作品按日期分文件夹保存，每个任务旁边有一份同名 .json 记录提示词和参数。</p>
      </div>

      <div className="inline">
        <button className="primary" disabled={busy} onClick={save}>
          保存
        </button>
        <button disabled={busy} onClick={test}>
          保存并测试连接
        </button>
      </div>
      {msg && <div className={msg.ok ? "ok" : "error"}>{msg.text}</div>}

      <p className="hint foot">
        密钥保存在系统凭据管理器里，不写入任何文件。自定义模型可以放在 {settings.config_dir}
        {settings.config_dir.includes("\\") ? "\\" : "/"}models.json，格式与内置目录相同。
      </p>
    </div>
  );
}
