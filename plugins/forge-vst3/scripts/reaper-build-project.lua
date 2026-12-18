local logpath = os.getenv('FORGE_BUILD_LOG') or 'forge-build.log'
local projectpath = os.getenv('FORGE_PROJECT') or 'forge-smoke.RPP'
local renderdir = os.getenv('FORGE_RENDER_DIR') or '.'
local renderpattern = os.getenv('FORGE_RENDER_PATTERN') or 'forge-render'
local cutoff = tonumber(os.getenv('FORGE_CUTOFF') or '')
local program = tonumber(os.getenv('FORGE_PROGRAM') or '')

local function log(s)
  local f = io.open(logpath, 'a')
  if f then
    f:write(s .. '\n')
    f:close()
  end
end

if reaper.CountTracks(0) == 0 then
  reaper.InsertTrackAtIndex(0, true)
end

local tr = reaper.GetTrack(0, 0)
reaper.GetSetMediaTrackInfo_String(tr, 'P_NAME', 'Forge compatibility', true)
reaper.SetCurrentBPM(0, 120, false)

local idx = reaper.TrackFX_AddByName(tr, 'VST3:Forge', false, -1000)
log('add VST3:Forge=' .. tostring(idx))
log('fxcount=' .. tostring(reaper.TrackFX_GetCount(tr)))

if idx >= 0 then
  local _, fxname = reaper.TrackFX_GetFXName(tr, idx, '')
  log('fxname=' .. tostring(fxname))
  log('paramcount=' .. tostring(reaper.TrackFX_GetNumParams(tr, idx)))
  if cutoff then
    local scalar_values = {cutoff, 0.75, 0.62, 0.58, 0.77, 0.66, 0.44}
    for param, value in ipairs(scalar_values) do
      log('setparam' .. tostring(param - 1) .. '=' ..
        tostring(reaper.TrackFX_SetParam(tr, idx, param - 1, value)) ..
        ' value=' .. tostring(value))
    end
  end
  if program then
    log('setparam13=' .. tostring(reaper.TrackFX_SetParam(tr, idx, 13, program)) ..
      ' value=' .. tostring(program))
    local value, minval, maxval = reaper.TrackFX_GetParam(tr, idx, 13)
    log('getparam13 value=' .. tostring(value) ..
      ' min=' .. tostring(minval) .. ' max=' .. tostring(maxval))
  end

  local item = reaper.CreateNewMIDIItemInProj(tr, 0, 1, false)
  local take = reaper.GetActiveTake(item)
  log('insertnote=' .. tostring(
    reaper.MIDI_InsertNote(take, false, false, 0, 960, 0, 60, 100, false)))
end

reaper.GetSetProjectInfo(0, 'RENDER_SETTINGS', 0, true)
reaper.GetSetProjectInfo(0, 'RENDER_BOUNDSFLAG', 0, true)
reaper.GetSetProjectInfo(0, 'RENDER_STARTPOS', 0, true)
reaper.GetSetProjectInfo(0, 'RENDER_ENDPOS', 2, true)
reaper.GetSetProjectInfo(0, 'RENDER_SRATE', 48000, true)
reaper.GetSetProjectInfo(0, 'RENDER_CHANNELS', 2, true)
reaper.GetSetProjectInfo(0, 'RENDER_TAILFLAG', 0, true)
reaper.GetSetProjectInfo_String(0, 'RENDER_FILE', renderdir, true)
reaper.GetSetProjectInfo_String(0, 'RENDER_PATTERN', renderpattern, true)
reaper.Main_SaveProjectEx(0, projectpath, 0)
log('saved')

local function quitloop()
  reaper.Main_OnCommand(40004, 0)
end
reaper.defer(quitloop)
