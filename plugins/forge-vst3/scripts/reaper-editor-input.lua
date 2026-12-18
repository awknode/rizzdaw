local logpath = os.getenv('FORGE_EDITOR_INPUT_LOG') or 'forge-editor-input.log'
local show_mode = tonumber(os.getenv('FORGE_OPEN_EDITOR_SHOW_MODE') or '3')
local frames = 0
local idx = -1
local tr = nil

local function log(s)
  local f = io.open(logpath, 'a')
  if f then
    f:write(s .. '\n')
    f:close()
  end
end

local function param2()
  if idx < 0 then return -1 end
  return reaper.TrackFX_GetParam(tr, idx, 2)
end

if reaper.CountTracks(0) == 0 then
  reaper.InsertTrackAtIndex(0, true)
end
tr = reaper.GetTrack(0, 0)
idx = reaper.TrackFX_AddByName(tr, 'VST3:Forge', false, -1000)
log('add VST3:Forge=' .. tostring(idx))
if idx >= 0 then
  reaper.TrackFX_Show(tr, idx, show_mode)
  log('open=' .. tostring(reaper.TrackFX_GetOpen(tr, idx)))
  log('param2 initial=' .. string.format('%.9f', param2()))
end

local function loop()
  frames = frames + 1
  if frames % 10 == 0 and idx >= 0 then
    log('param2 frame' .. tostring(frames) .. '=' .. string.format('%.9f', param2()))
  end
  if frames == 30 and idx >= 0 then
    log('ready frames=' .. tostring(frames) .. ' open=' .. tostring(reaper.TrackFX_GetOpen(tr, idx)))
  end
  if frames < 160 then
    reaper.defer(loop)
  else
    log('done param2=' .. string.format('%.9f', param2()))
    reaper.Main_OnCommand(40004, 0)
  end
end
reaper.defer(loop)
